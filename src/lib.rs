//! VIper VR Motion Controls (experimental): Quest / Touch motion controllers for VIper VR.
//!
//! An add-on, kept apart from VIper VR so that VIper VR itself stays a pure Xbox / PlayStation
//! controller mod. It shares VIper VR's OpenXR session instead of opening its own (a game can only
//! have one): VIper VR's `motion.attach` export hands out a block it fills with the controllers'
//! state each headset frame (see `link.rs`).
//!
//! * Controller mapping (`mapping.rs`): sticks, triggers, grips and buttons become an Xbox
//!   controller (`xinput.rs`), so every game situation works as with a pad. Remappable per button,
//!   Left-Handed swaps the hands.
//! * Hand-aimed guns (experimental, off by default, `aim.rs`): on foot with a gun, hold the aiming
//!   hand's grip to raise the gun where the controller points; its trigger fires.
//!
//! Settings (mod store, also in the menu): `controls`, `hand_aim`, `left_handed`, `deadzone`,
//! `layout` (`a=a,lb=lgrip,...`, only what differs from the default).

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod aim;
mod link;
mod mapping;
mod xinput;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use mapping::{Layout, Options, Output, Pad, Source};
use viper::gun::GunTask;
use viper::host::Mutex;
use viper::menu::{Event as MenuEvent, Menu, MenuHandler, Page, Row};
use viper::{Args, Game, Mod, Result};

viper::register!(register);

const K_CONTROLS: &str = "controls";
const K_HAND_AIM: &str = "hand_aim";
const K_LEFT_HANDED: &str = "left_handed";
const K_DEADZONE: &str = "deadzone";
const K_LAYOUT: &str = "layout";

/// Grip past this raises the hand-aimed gun; trigger past this fires.
const GRIP_RAISE: f32 = 0.6;
const TRIGGER_FIRE: f32 = 0.6;
/// How far along the hand's ray the gun aims (m).
const AIM_RANGE: f32 = 60.0;
/// Held trigger: one round this often.
const FIRE_REPEAT_MS: u64 = 160;
/// Ask VIper VR for the block again this often while there is none (or it went stale).
const ATTACH_RETRY_MS: u64 = 3_000;
/// Look for XInput imports again this often (a module may load late).
const HOOK_RESCAN_MS: u64 = 30_000;

// --- Shared with the XInput hook thread ------------------------------------------------------------

static CONTROLS_ON: AtomicBool = AtomicBool::new(false);
/// Physical sources the hand-aimed gun owns right now (read as released by the mapping).
static RESERVED: AtomicU32 = AtomicU32::new(0);
static MAPPING: Mutex<(Layout, Options, mapping::State)> = Mutex::new((
    Layout { map: [Source::None; mapping::OUTPUTS] },
    Options { left_handed: false, deadzone: 0.15, shift: Source::Menu },
    mapping::State::new(),
));

/// The virtual controller right now (called from the XInput hook).
fn virtual_pad(now_ms: u64) -> Option<Pad> {
    if !CONTROLS_ON.load(Ordering::Acquire) {
        return None;
    }
    let s = link::block()?.fresh(now_ms, link::INPUT_MAX_AGE_MS)?;
    if s.valid & (link::V_LEFT_ACTIVE | link::V_RIGHT_ACTIVE) == 0 {
        return None;
    }
    let reserved = RESERVED.load(Ordering::Acquire);
    let pad = {
        let mut m = MAPPING.lock();
        let (layout, opt, st) = &mut *m;
        mapping::map(&s, layout, opt, reserved, st, now_ms)
    };
    if pad.buttons != 0 {
        // Lets open VIper menus (which read controllers directly) see the buttons too.
        viper::host::publish_raw_pad_buttons(pad.buttons);
    }
    Some(pad)
}

// --- Config -----------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Config {
    controls: bool,
    hand_aim: bool,
    left_handed: bool,
    deadzone: f32,
    layout: Layout,
}

impl Default for Config {
    fn default() -> Self {
        Self { controls: true, hand_aim: false, left_handed: false, deadzone: 0.15, layout: Layout::default() }
    }
}

impl Config {
    fn load(g: &Game<'_>) -> Self {
        let st = g.store();
        let mut c = Config::default();
        if let Some(v) = st.get_bool(K_CONTROLS) {
            c.controls = v;
        }
        if let Some(v) = st.get_bool(K_HAND_AIM) {
            c.hand_aim = v;
        }
        if let Some(v) = st.get_bool(K_LEFT_HANDED) {
            c.left_handed = v;
        }
        if let Some(v) = st.get_f64(K_DEADZONE) {
            c.deadzone = (v as f32).clamp(0.0, 0.5);
        }
        if let Some(v) = st.get(K_LAYOUT) {
            c.layout = Layout::from_setting(&v);
        }
        c
    }

    fn save(&self, g: &Game<'_>) {
        let st = g.store();
        let b = |v: bool| if v { "true" } else { "false" };
        let _ = st.set(K_CONTROLS, b(self.controls));
        let _ = st.set(K_HAND_AIM, b(self.hand_aim));
        let _ = st.set(K_LEFT_HANDED, b(self.left_handed));
        let _ = st.set(K_DEADZONE, format!("{:.2}", self.deadzone));
        let _ = st.set(K_LAYOUT, self.layout.to_setting());
    }

    /// Pushes the settings to the hook thread.
    fn publish(&self) {
        {
            let mut m = MAPPING.lock();
            m.0 = self.layout;
            m.1 = Options { left_handed: self.left_handed, deadzone: self.deadzone, shift: Source::Menu };
        }
        CONTROLS_ON.store(self.controls, Ordering::Release);
    }

    /// The physical grip and trigger of the aiming hand, and its aim pose / valid bit.
    fn aim_hand(&self) -> (Source, Source, usize, u32) {
        if self.left_handed {
            (Source::LeftGrip, Source::LeftTrigger, link::P_LEFT_AIM, link::V_LEFT_AIM)
        } else {
            (Source::RightGrip, Source::RightTrigger, link::P_RIGHT_AIM, link::V_RIGHT_AIM)
        }
    }
}

// --- State -------------------------------------------------------------------------------------------

#[derive(Default)]
struct State {
    config: Config,
    last_attach_ms: u64,
    last_hook_scan_ms: u64,
    hook_slots: usize,
    attach_error: Option<&'static str>,
    aiming: bool,
    trigger_was_down: bool,
    next_shot_ms: u64,
    logged_aim_error: bool,
}

type Shared = Rc<RefCell<State>>;

/// What the menu's status row says.
fn status_text(st: &State, now_ms: u64) -> String {
    let Some(b) = link::block() else {
        return String::from(st.attach_error.unwrap_or("Looking for VIper VR"));
    };
    match b.status.load(Ordering::Acquire) {
        link::S_FAILED => return String::from("Headset runtime refused the controllers (see VIper VR log)"),
        link::S_IDLE => return String::from("Waiting for VIper VR's headset session"),
        _ => {}
    }
    let Some(s) = b.fresh(now_ms, 1_000) else {
        return String::from("Headset session paused");
    };
    let hand = |on: bool| if on { "on" } else { "off" };
    format!(
        "Left {}, right {}{}{}",
        hand(s.valid & link::V_LEFT_ACTIVE != 0),
        hand(s.valid & link::V_RIGHT_ACTIVE != 0),
        if s.valid & link::V_FOCUSED == 0 { ", no input focus" } else { "" },
        if st.config.controls && st.hook_slots == 0 { ", no XInput import found" } else { "" },
    )
}

/// Asks VIper VR for the block when there is none (or it stopped updating), and keeps the
/// heartbeat going while a feature wants the controllers.
fn keep_attached(g: &Game<'_>, st: &mut State, now: u64) {
    let wanted = st.config.controls || st.config.hand_aim;
    if !wanted {
        return;
    }
    let stale = link::block().is_some_and(|b| {
        b.status.load(Ordering::Acquire) == link::S_RUNNING
            && now.saturating_sub(b.updated_ms.load(Ordering::Acquire)) > 5_000
    });
    if (link::block().is_none() || stale) && now.saturating_sub(st.last_attach_ms) >= ATTACH_RETRY_MS {
        st.last_attach_ms = now;
        match g.call_export(link::VR_MODULE, link::ATTACH_EXPORT, &Args::new()) {
            Ok(a) => {
                let (abi, addr) = (a.int(0).unwrap_or(0), a.int(1).unwrap_or(0));
                if link::adopt(abi, addr) {
                    st.attach_error = None;
                    viper::log!("viper-vr-motion: attached to VIper VR (abi {abi})");
                } else {
                    st.attach_error = Some("VIper VR is too old or too new for this add-on");
                }
            }
            Err(_) => st.attach_error = Some("VIper VR 0.3.12 or later not running"),
        }
    }
    if let Some(b) = link::block() {
        b.heartbeat(now);
    }
}

fn keep_hooked(st: &mut State, now: u64) {
    if !st.config.controls {
        return;
    }
    if st.last_hook_scan_ms == 0 || now.saturating_sub(st.last_hook_scan_ms) >= HOOK_RESCAN_MS {
        st.last_hook_scan_ms = now.max(1);
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            xinput::set_source(virtual_pad);
            let n = xinput::install();
            if n != st.hook_slots {
                viper::log!("viper-vr-motion: virtual controller on {n} XInput import(s)");
            }
            st.hook_slots = n;
        }
    }
}

fn stop_aiming(g: &Game<'_>, st: &mut State) {
    if st.aiming {
        if let Ok(me) = g.player() {
            let _ = me.stop_aiming();
        }
        st.aiming = false;
    }
    st.trigger_was_down = false;
}

/// Hand-aimed gun: grip raises the gun where the hand points, trigger fires.
fn hand_aim_tick(g: &Game<'_>, st: &mut State, now: u64) {
    let cfg = st.config.clone();
    let (grip_src, trig_src, aim_pose, aim_valid) = cfg.aim_hand();
    let snap = link::block().and_then(|b| b.fresh(now, 500));
    let me = g.player().ok();
    let usable = cfg.hand_aim
        && snap.is_some()
        && me.as_ref().is_some_and(|p| p.vehicle().ok().flatten().is_none() && p.is_armed().unwrap_or(false));
    if !usable {
        RESERVED.store(0, Ordering::Release);
        stop_aiming(g, st);
        return;
    }
    let (Some(s), Some(me)) = (snap, me) else { return };
    // On foot with a weapon: this hand's grip and trigger are the gun's, not the pad's.
    RESERVED.store(grip_src.bit() | trig_src.bit(), Ordering::Release);

    let axis = |src: Source| match src {
        Source::LeftGrip => s.axes[link::AX_LEFT_GRIP],
        Source::RightGrip => s.axes[link::AX_RIGHT_GRIP],
        Source::LeftTrigger => s.axes[link::AX_LEFT_TRIGGER],
        _ => s.axes[link::AX_RIGHT_TRIGGER],
    };
    if axis(grip_src) < GRIP_RAISE || !s.has(link::V_HEAD | aim_valid) {
        stop_aiming(g, st);
        return;
    }
    let cam = g.rendered_camera();
    let Some(target) = aim::aim_target(cam.position, cam.rotation, s.poses[link::P_HEAD], s.poses[aim_pose], AIM_RANGE)
    else {
        return;
    };
    let ready = match me.aim_at(target) {
        Ok(state) => {
            st.aiming = true;
            state == GunTask::Ready
        }
        Err(e) => {
            if !st.logged_aim_error {
                st.logged_aim_error = true;
                viper::log!("viper-vr-motion: hand aim: {e:?}");
            }
            false
        }
    };
    let trigger = axis(trig_src) >= TRIGGER_FIRE;
    if trigger && ready && (!st.trigger_was_down || now >= st.next_shot_ms) {
        if let Ok(true) = me.fire_round_at(target) {
            st.next_shot_ms = now + FIRE_REPEAT_MS;
        }
    }
    st.trigger_was_down = trigger;
}

fn tick(g: &Game<'_>, s: &Shared) {
    let now = g.now_ms();
    let mut st = s.borrow_mut();
    keep_attached(g, &mut st, now);
    keep_hooked(&mut st, now);
    hand_aim_tick(g, &mut st, now);
}

// --- Menu -------------------------------------------------------------------------------------------

const PAGE_MAIN: u32 = 1;
const PAGE_LAYOUT: u32 = 2;
const DEADZONES: [f32; 6] = [0.05, 0.10, 0.15, 0.20, 0.25, 0.30];

struct MotionMenu {
    shared: Shared,
}

impl MotionMenu {
    fn main_page(&self, now: u64) -> Page {
        let st = self.shared.borrow();
        let c = &st.config;
        Page::new(
            PAGE_MAIN,
            "VIper VR Motion Controls",
            alloc::vec![
                Row::toggle("Controller Mapping", c.controls)
                    .description("Touch controllers act as an Xbox controller: sticks, triggers, grips, buttons. Menu tap = Start, Menu hold = Shift (right stick = D-pad, A = Back)."),
                Row::toggle("Hand-Aimed Guns (experimental)", c.hand_aim)
                    .description("On foot with a gun: hold the aiming hand's grip to raise the gun where the controller points; its trigger fires."),
                Row::toggle("Left-Handed", c.left_handed)
                    .description("Swaps the hands: right stick moves, left stick looks, the left hand aims the gun."),
                Row::action("Stick Deadzone").detail(format!("{:.0}%", c.deadzone * 100.0)),
                Row::submenu("Button Layout").description("Pick which Touch input presses each Xbox button."),
                Row::action("Reset Button Layout"),
                Row::action("Status").detail(status_text(&st, now)),
            ],
        )
    }

    fn layout_page(&self) -> Page {
        let st = self.shared.borrow();
        let rows: Vec<Row> = Output::ALL
            .iter()
            .map(|&o| Row::action(o.label()).detail(st.config.layout.get(o).label()))
            .collect();
        Page::new(PAGE_LAYOUT, "Button Layout", rows)
    }

    fn changed(&self, g: &Game<'_>) {
        let st = self.shared.borrow();
        st.config.save(g);
        st.config.publish();
    }

    fn refresh(&self, g: &Game<'_>, menu: &mut Menu) {
        let now = g.now_ms();
        let page = match menu.page().map(|p| p.id) {
            Some(PAGE_LAYOUT) => self.layout_page(),
            _ => self.main_page(now),
        };
        if let Some(p) = menu.page_mut() {
            let sel = p.selected();
            p.set_rows(page.rows);
            p.select(sel);
        }
    }
}

impl MenuHandler for MotionMenu {
    fn open(&mut self, g: &Game<'_>) -> Result<Page> {
        Ok(self.main_page(g.now_ms()))
    }

    fn event(&mut self, g: &Game<'_>, menu: &mut Menu, event: MenuEvent) -> Result<()> {
        match event {
            MenuEvent::Toggled { page: PAGE_MAIN, row, on } => {
                {
                    let mut st = self.shared.borrow_mut();
                    match row {
                        0 => st.config.controls = on,
                        1 => st.config.hand_aim = on,
                        2 => st.config.left_handed = on,
                        _ => {}
                    }
                }
                self.changed(g);
            }
            MenuEvent::Selected { page: PAGE_MAIN, row } => match row {
                3 => {
                    {
                        let mut st = self.shared.borrow_mut();
                        let i = DEADZONES.iter().position(|d| (d - st.config.deadzone).abs() < 0.01).unwrap_or(1);
                        st.config.deadzone = DEADZONES[(i + 1) % DEADZONES.len()];
                    }
                    self.changed(g);
                    self.refresh(g, menu);
                }
                4 => menu.push(self.layout_page()),
                5 => {
                    self.shared.borrow_mut().config.layout = Layout::default();
                    self.changed(g);
                    let _ = g.notify("VIper VR Motion: button layout reset");
                }
                _ => self.refresh(g, menu),
            },
            MenuEvent::Selected { page: PAGE_LAYOUT, row } => {
                if let Some(&o) = Output::ALL.get(row) {
                    {
                        let mut st = self.shared.borrow_mut();
                        let next = st.config.layout.get(o).next();
                        st.config.layout.set(o, next);
                    }
                    self.changed(g);
                    self.refresh(g, menu);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn tick(&mut self, g: &Game<'_>, menu: &mut Menu) {
        if menu.page().map(|p| p.id) == Some(PAGE_MAIN) {
            self.refresh(g, menu);
        }
    }
}

// --- Registration -----------------------------------------------------------------------------------

#[cfg_attr(test, allow(dead_code))]
fn register(m: &mut Mod) {
    m.author("VIper").description(
        "VIper VR Motion Controls (experimental): Quest / Touch motion controllers for VIper VR. Controller mapping (remappable, left-handed) and hand-aimed guns.",
    );
    let shared: Shared = Rc::new(RefCell::new(State::default()));
    m.mod_menu(MotionMenu { shared: shared.clone() });

    let s = shared.clone();
    m.on_start(move |g| {
        let cfg = Config::load(g);
        cfg.publish();
        s.borrow_mut().config = cfg;
        let s2 = s.clone();
        g.every(1, move |g| {
            tick(g, &s2);
            Ok(viper::Flow::Continue)
        });
        Ok(())
    });

    let s = shared.clone();
    m.on_unload(move |g| {
        CONTROLS_ON.store(false, Ordering::Release);
        RESERVED.store(0, Ordering::Release);
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        xinput::uninstall();
        stop_aiming(g, &mut s.borrow_mut());
        link::forget();
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_default_matches_hook_defaults() {
        let c = Config::default();
        assert!(c.controls && !c.hand_aim && !c.left_handed);
        assert_eq!(c.layout, Layout::default());
        assert_eq!(c.aim_hand().0, Source::RightGrip);
        let l = Config { left_handed: true, ..Config::default() };
        assert_eq!(l.aim_hand(), (Source::LeftGrip, Source::LeftTrigger, link::P_LEFT_AIM, link::V_LEFT_AIM));
    }

    #[test]
    fn virtual_pad_is_off_without_block_or_switch() {
        CONTROLS_ON.store(false, Ordering::Release);
        assert!(virtual_pad(1000).is_none());
        CONTROLS_ON.store(true, Ordering::Release);
        link::forget();
        assert!(virtual_pad(1000).is_none());
        CONTROLS_ON.store(false, Ordering::Release);
    }
}
