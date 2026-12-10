//! Touch controllers -> an Xbox controller, with a remappable layout.
//!
//! The game already knows what every Xbox button does in every situation (on foot, driving, in its
//! menus), so the controllers are turned into an Xbox controller and the game does the rest.
//!
//! Default layout (Quest / Touch):
//!
//! | Touch                  | Xbox                    |
//! |------------------------|-------------------------|
//! | left stick             | left stick (move)       |
//! | right stick            | right stick (look)      |
//! | A / B / X / Y          | A / B / X / Y           |
//! | left / right trigger   | LT / RT                 |
//! | left / right grip      | LB / RB                 |
//! | stick clicks           | L3 / R3                 |
//! | menu (tap)             | Start                   |
//! | menu (hold)            | Shift: right stick = D-pad, A = Back (View) |
//!
//! Every Xbox output can take any Touch source (the `layout` setting); Left-Handed swaps the
//! hands. A source mapped to several outputs presses all of them.

use alloc::string::String;
use alloc::vec::Vec;

use crate::link::{self, Snapshot};

/// A Touch input that can drive an Xbox output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Source {
    None = 0,
    A,
    B,
    X,
    Y,
    Menu,
    LeftStickClick,
    RightStickClick,
    LeftTrigger,
    RightTrigger,
    LeftGrip,
    RightGrip,
}

impl Source {
    pub const ALL: [Source; 12] = [
        Source::None,
        Source::A,
        Source::B,
        Source::X,
        Source::Y,
        Source::Menu,
        Source::LeftStickClick,
        Source::RightStickClick,
        Source::LeftTrigger,
        Source::RightTrigger,
        Source::LeftGrip,
        Source::RightGrip,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Source::None => "none",
            Source::A => "a",
            Source::B => "b",
            Source::X => "x",
            Source::Y => "y",
            Source::Menu => "menu",
            Source::LeftStickClick => "lstick",
            Source::RightStickClick => "rstick",
            Source::LeftTrigger => "ltrigger",
            Source::RightTrigger => "rtrigger",
            Source::LeftGrip => "lgrip",
            Source::RightGrip => "rgrip",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::None => "Nothing",
            Source::A => "A",
            Source::B => "B",
            Source::X => "X",
            Source::Y => "Y",
            Source::Menu => "Menu",
            Source::LeftStickClick => "Left Stick Click",
            Source::RightStickClick => "Right Stick Click",
            Source::LeftTrigger => "Left Trigger",
            Source::RightTrigger => "Right Trigger",
            Source::LeftGrip => "Left Grip",
            Source::RightGrip => "Right Grip",
        }
    }

    pub fn parse(s: &str) -> Option<Source> {
        Source::ALL.iter().copied().find(|x| x.name().eq_ignore_ascii_case(s.trim()))
    }

    /// The bit of this source in a reservation mask.
    pub const fn bit(self) -> u32 {
        1 << (self as u8)
    }

    /// The other hand's source (Left-Handed).
    pub fn mirrored(self) -> Source {
        match self {
            Source::A => Source::X,
            Source::B => Source::Y,
            Source::X => Source::A,
            Source::Y => Source::B,
            Source::LeftStickClick => Source::RightStickClick,
            Source::RightStickClick => Source::LeftStickClick,
            Source::LeftTrigger => Source::RightTrigger,
            Source::RightTrigger => Source::LeftTrigger,
            Source::LeftGrip => Source::RightGrip,
            Source::RightGrip => Source::LeftGrip,
            other => other,
        }
    }

    pub fn next(self) -> Source {
        let i = Source::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Source::ALL[(i + 1) % Source::ALL.len()]
    }
}

/// An Xbox controller output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Lt,
    Rt,
    L3,
    R3,
    Start,
    Back,
    Up,
    Down,
    Left,
    Right,
}

pub const OUTPUTS: usize = 16;

impl Output {
    pub const ALL: [Output; OUTPUTS] = [
        Output::A,
        Output::B,
        Output::X,
        Output::Y,
        Output::Lb,
        Output::Rb,
        Output::Lt,
        Output::Rt,
        Output::L3,
        Output::R3,
        Output::Start,
        Output::Back,
        Output::Up,
        Output::Down,
        Output::Left,
        Output::Right,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Output::A => "a",
            Output::B => "b",
            Output::X => "x",
            Output::Y => "y",
            Output::Lb => "lb",
            Output::Rb => "rb",
            Output::Lt => "lt",
            Output::Rt => "rt",
            Output::L3 => "l3",
            Output::R3 => "r3",
            Output::Start => "start",
            Output::Back => "back",
            Output::Up => "up",
            Output::Down => "down",
            Output::Left => "left",
            Output::Right => "right",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Output::A => "Xbox A",
            Output::B => "Xbox B",
            Output::X => "Xbox X",
            Output::Y => "Xbox Y",
            Output::Lb => "Xbox LB",
            Output::Rb => "Xbox RB",
            Output::Lt => "Xbox LT",
            Output::Rt => "Xbox RT",
            Output::L3 => "Xbox L3",
            Output::R3 => "Xbox R3",
            Output::Start => "Xbox Start",
            Output::Back => "Xbox Back (View)",
            Output::Up => "D-pad Up",
            Output::Down => "D-pad Down",
            Output::Left => "D-pad Left",
            Output::Right => "D-pad Right",
        }
    }

    /// The `XINPUT_GAMEPAD_*` bit (0 for the triggers, which are analog).
    pub const fn xinput_bit(self) -> u16 {
        match self {
            Output::Up => 0x0001,
            Output::Down => 0x0002,
            Output::Left => 0x0004,
            Output::Right => 0x0008,
            Output::Start => 0x0010,
            Output::Back => 0x0020,
            Output::L3 => 0x0040,
            Output::R3 => 0x0080,
            Output::Lb => 0x0100,
            Output::Rb => 0x0200,
            Output::A => 0x1000,
            Output::B => 0x2000,
            Output::X => 0x4000,
            Output::Y => 0x8000,
            Output::Lt | Output::Rt => 0,
        }
    }

    pub fn parse(s: &str) -> Option<Output> {
        Output::ALL.iter().copied().find(|x| x.name().eq_ignore_ascii_case(s.trim()))
    }

    fn index(self) -> usize {
        Output::ALL.iter().position(|&o| o == self).unwrap_or(0)
    }
}

/// Which Touch source drives each Xbox output (indexed like [`Output::ALL`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub map: [Source; OUTPUTS],
}

impl Default for Layout {
    fn default() -> Self {
        let mut l = Layout { map: [Source::None; OUTPUTS] };
        for (o, s) in [
            (Output::A, Source::A),
            (Output::B, Source::B),
            (Output::X, Source::X),
            (Output::Y, Source::Y),
            (Output::Lb, Source::LeftGrip),
            (Output::Rb, Source::RightGrip),
            (Output::Lt, Source::LeftTrigger),
            (Output::Rt, Source::RightTrigger),
            (Output::L3, Source::LeftStickClick),
            (Output::R3, Source::RightStickClick),
            (Output::Start, Source::Menu),
        ] {
            l.set(o, s);
        }
        l
    }
}

impl Layout {
    pub fn get(&self, o: Output) -> Source {
        self.map[o.index()]
    }

    pub fn set(&mut self, o: Output, s: Source) {
        self.map[o.index()] = s;
    }

    /// `a=a,b=b,lb=lgrip,...`: only the outputs that differ from the default.
    pub fn to_setting(&self) -> String {
        let def = Layout::default();
        let mut parts: Vec<String> = Vec::new();
        for o in Output::ALL {
            if self.get(o) != def.get(o) {
                parts.push(alloc::format!("{}={}", o.name(), self.get(o).name()));
            }
        }
        parts.join(",")
    }

    /// Parses [`Layout::to_setting`] on top of the default; unknown entries are skipped.
    pub fn from_setting(s: &str) -> Layout {
        let mut l = Layout::default();
        for part in s.split(',') {
            let Some((o, src)) = part.split_once('=') else { continue };
            if let (Some(o), Some(src)) = (Output::parse(o), Source::parse(src)) {
                l.set(o, src);
            }
        }
        l
    }
}

/// Options that aren't per button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Swap the hands: left stick looks, right stick moves, and every source mirrors.
    pub left_handed: bool,
    /// Stick deadzone (0..0.5).
    pub deadzone: f32,
    /// The source that, held, turns on the Shift layer (tap still sends its own outputs).
    pub shift: Source,
}

impl Default for Options {
    fn default() -> Self {
        Self { left_handed: false, deadzone: 0.15, shift: Source::Menu }
    }
}

/// An Xbox controller state (`XINPUT_GAMEPAD`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pad {
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

/// Held this long, the shift source is Shift; shorter it is a tap.
pub const SHIFT_HOLD_MS: u64 = 300;
/// How long a shift tap holds its outputs down.
pub const TAP_PULSE_MS: u64 = 120;
/// Analog trigger / grip as a button.
pub const PRESS: f32 = 0.5;
/// Stick deflection that presses a D-pad direction (Shift layer).
pub const DPAD_PRESS: f32 = 0.6;

/// Shift / tap tracking between calls.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    shift_down_ms: Option<u64>,
    /// Something else was pressed while the shift source was down: its release is no tap.
    dirty: bool,
    tap_until_ms: u64,
}

impl State {
    pub const fn new() -> Self {
        Self { shift_down_ms: None, dirty: false, tap_until_ms: 0 }
    }
}

/// The raw value (0..1) of a source; reserved sources read 0.
fn value(s: &Snapshot, src: Source, reserved: u32) -> f32 {
    if src.bit() & reserved != 0 {
        return 0.0;
    }
    let b = |bit: u32| if s.buttons & bit != 0 { 1.0 } else { 0.0 };
    match src {
        Source::None => 0.0,
        Source::A => b(link::B_A),
        Source::B => b(link::B_B),
        Source::X => b(link::B_X),
        Source::Y => b(link::B_Y),
        Source::Menu => b(link::B_MENU),
        Source::LeftStickClick => b(link::B_LEFT_STICK),
        Source::RightStickClick => b(link::B_RIGHT_STICK),
        Source::LeftTrigger => s.axes[link::AX_LEFT_TRIGGER],
        Source::RightTrigger => s.axes[link::AX_RIGHT_TRIGGER],
        Source::LeftGrip => s.axes[link::AX_LEFT_GRIP],
        Source::RightGrip => s.axes[link::AX_RIGHT_GRIP],
    }
    .clamp(0.0, 1.0)
}

/// Radial deadzone, rescaled so the edge of the deadzone is 0 and full deflection is 1.
pub fn deadzone(x: f32, y: f32, dz: f32) -> (f32, f32) {
    let (x, y) = (if x.is_finite() { x } else { 0.0 }, if y.is_finite() { y } else { 0.0 });
    let m = libm::sqrtf(x * x + y * y);
    if m <= dz || m <= 0.0 {
        return (0.0, 0.0);
    }
    let scaled = ((m - dz) / (1.0 - dz).max(1e-3)).min(1.0);
    (x / m * scaled, y / m * scaled)
}

fn axis_i16(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0) as i16
}

/// One mapping step. `reserved`: [`Source::bit`]s other parts of the mod own right now (the
/// hand-aimed gun's grip and trigger); they read as released.
pub fn map(s: &Snapshot, layout: &Layout, opt: &Options, reserved: u32, st: &mut State, now_ms: u64) -> Pad {
    let src = |x: Source| if opt.left_handed { x.mirrored() } else { x };
    let mut pad = Pad::default();

    let (mut mx, mut my) = (s.axes[link::AX_LEFT_X], s.axes[link::AX_LEFT_Y]);
    let (mut lx, mut ly) = (s.axes[link::AX_RIGHT_X], s.axes[link::AX_RIGHT_Y]);
    if opt.left_handed {
        core::mem::swap(&mut mx, &mut lx);
        core::mem::swap(&mut my, &mut ly);
    }
    let dz = opt.deadzone.clamp(0.0, 0.5);
    let (mx, my) = deadzone(mx, my, dz);
    let (lx, ly) = deadzone(lx, ly, dz);

    // Shift: the shift source held past SHIFT_HOLD_MS is Shift; a shorter press with nothing else
    // pressed meanwhile is a tap that sends the shift source's own outputs.
    let shift_src = src(opt.shift);
    let shift_held = opt.shift != Source::None && value(s, shift_src, reserved) >= PRESS;
    let mut shift = false;
    match (shift_held, st.shift_down_ms) {
        (true, None) => {
            st.shift_down_ms = Some(now_ms);
            st.dirty = false;
        }
        (true, Some(t)) => shift = now_ms.saturating_sub(t) >= SHIFT_HOLD_MS,
        (false, Some(t)) => {
            if !st.dirty && now_ms.saturating_sub(t) < SHIFT_HOLD_MS {
                st.tap_until_ms = now_ms + TAP_PULSE_MS;
            }
            st.shift_down_ms = None;
        }
        (false, None) => {}
    }
    let tapping = now_ms < st.tap_until_ms;

    if shift {
        let dirs = [
            (ly >= DPAD_PRESS, Output::Up),
            (ly <= -DPAD_PRESS, Output::Down),
            (lx <= -DPAD_PRESS, Output::Left),
            (lx >= DPAD_PRESS, Output::Right),
        ];
        for (on, o) in dirs {
            if on {
                pad.buttons |= o.xinput_bit();
            }
        }
    } else {
        pad.rx = axis_i16(lx);
        pad.ry = axis_i16(ly);
    }
    pad.lx = axis_i16(mx);
    pad.ly = axis_i16(my);

    for o in Output::ALL {
        let configured = layout.get(o);
        if configured == Source::None {
            continue;
        }
        let from = src(configured);
        let v = if configured == opt.shift {
            // The shift source only presses its own outputs on a tap.
            if tapping { 1.0 } else { 0.0 }
        } else {
            value(s, from, reserved)
        };
        let mut v = v;
        // Shift + (A's source) = Back; A itself stays up.
        if shift && o == Output::A && v >= PRESS {
            pad.buttons |= Output::Back.xinput_bit();
            v = 0.0;
        }
        match o {
            Output::Lt => pad.lt = pad.lt.max((v * 255.0) as u8),
            Output::Rt => pad.rt = pad.rt.max((v * 255.0) as u8),
            _ if v >= PRESS => pad.buttons |= o.xinput_bit(),
            _ => {}
        }
    }
    if shift_held && (pad.buttons != 0 || pad.lt != 0 || pad.rt != 0) {
        st.dirty = true;
    }
    pad
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snapshot {
        Snapshot { valid: link::V_LEFT_ACTIVE | link::V_RIGHT_ACTIVE | link::V_FOCUSED, ..Snapshot::default() }
    }

    #[test]
    fn default_layout_maps_buttons_triggers_and_sticks() {
        let mut s = snap();
        s.buttons = link::B_A | link::B_Y | link::B_LEFT_STICK;
        s.axes[link::AX_LEFT_TRIGGER] = 1.0;
        s.axes[link::AX_RIGHT_TRIGGER] = 0.5;
        s.axes[link::AX_RIGHT_GRIP] = 0.9;
        s.axes[link::AX_LEFT_X] = 1.0;
        s.axes[link::AX_RIGHT_Y] = -1.0;
        let mut st = State::default();
        let p = map(&s, &Layout::default(), &Options::default(), 0, &mut st, 0);
        assert_eq!(p.buttons, 0x1000 | 0x8000 | 0x0040 | 0x0200);
        assert_eq!(p.lt, 255);
        assert_eq!(p.rt, 127);
        assert_eq!(p.lx, 32767);
        assert_eq!(p.ly, 0);
        assert_eq!(p.ry, -32767);
    }

    #[test]
    fn deadzone_rescales() {
        assert_eq!(deadzone(0.1, 0.0, 0.15), (0.0, 0.0));
        let (x, y) = deadzone(1.0, 0.0, 0.15);
        assert!((x - 1.0).abs() < 1e-6 && y == 0.0);
        let (x, _) = deadzone(0.575, 0.0, 0.15);
        assert!((x - 0.5).abs() < 1e-3);
        assert_eq!(deadzone(f32::NAN, 0.0, 0.15), (0.0, 0.0));
    }

    #[test]
    fn menu_tap_is_start_and_hold_is_shift() {
        let l = Layout::default();
        let o = Options::default();
        let mut st = State::default();
        let mut s = snap();
        // Tap: down at 0, up at 100 -> Start pulse.
        s.buttons = link::B_MENU;
        assert_eq!(map(&s, &l, &o, 0, &mut st, 0).buttons, 0);
        s.buttons = 0;
        assert_eq!(map(&s, &l, &o, 0, &mut st, 100).buttons, 0x0010);
        assert_eq!(map(&s, &l, &o, 0, &mut st, 100 + TAP_PULSE_MS).buttons, 0);

        // Hold: right stick becomes the D-pad, A becomes Back, and no Start on release.
        let mut st = State::default();
        s.buttons = link::B_MENU;
        map(&s, &l, &o, 0, &mut st, 1000);
        s.axes[link::AX_RIGHT_Y] = 1.0;
        let p = map(&s, &l, &o, 0, &mut st, 1000 + SHIFT_HOLD_MS);
        assert_eq!(p.buttons, 0x0001);
        assert_eq!(p.ry, 0, "look stick is the D-pad while shifted");
        s.buttons = link::B_MENU | link::B_A;
        s.axes[link::AX_RIGHT_Y] = 0.0;
        let p = map(&s, &l, &o, 0, &mut st, 1400);
        assert_eq!(p.buttons, 0x0020, "Shift + A = Back, not A");
        s.buttons = 0;
        assert_eq!(map(&s, &l, &o, 0, &mut st, 1500).buttons, 0);
    }

    #[test]
    fn shift_used_quickly_is_not_a_tap() {
        let l = Layout::default();
        let o = Options::default();
        let mut st = State::default();
        let mut s = snap();
        s.buttons = link::B_MENU;
        map(&s, &l, &o, 0, &mut st, 0);
        // A pressed before the hold time: still A (not shifted yet) ...
        s.buttons = link::B_MENU | link::B_A;
        assert_eq!(map(&s, &l, &o, 0, &mut st, 50).buttons, 0x1000);
        // ... and the release is no tap, so no Start.
        s.buttons = 0;
        assert_eq!(map(&s, &l, &o, 0, &mut st, 100).buttons, 0);
    }

    #[test]
    fn reserved_sources_read_released() {
        let mut s = snap();
        s.axes[link::AX_RIGHT_TRIGGER] = 1.0;
        s.axes[link::AX_RIGHT_GRIP] = 1.0;
        let mut st = State::default();
        let r = Source::RightTrigger.bit() | Source::RightGrip.bit();
        let p = map(&s, &Layout::default(), &Options::default(), r, &mut st, 0);
        assert_eq!((p.rt, p.buttons), (0, 0));
    }

    #[test]
    fn left_handed_swaps_hands() {
        let mut s = snap();
        s.axes[link::AX_RIGHT_X] = 1.0; // right stick moves when left-handed
        s.axes[link::AX_LEFT_TRIGGER] = 1.0; // left trigger fires (RT)
        s.buttons = link::B_X; // X acts as A
        let o = Options { left_handed: true, ..Options::default() };
        let mut st = State::default();
        let p = map(&s, &Layout::default(), &o, 0, &mut st, 0);
        assert_eq!(p.lx, 32767);
        assert_eq!(p.rx, 0);
        assert_eq!(p.rt, 255);
        assert_eq!(p.lt, 0);
        assert_eq!(p.buttons, 0x1000);
    }

    #[test]
    fn layout_setting_roundtrip_and_remap() {
        let mut l = Layout::default();
        assert_eq!(l.to_setting(), "");
        l.set(Output::Y, Source::RightStickClick);
        l.set(Output::Up, Source::Y);
        let text = l.to_setting();
        assert_eq!(text, "y=rstick,up=y");
        assert_eq!(Layout::from_setting(&text), l);
        assert_eq!(Layout::from_setting("junk,zz=a,a=qq"), Layout::default());

        let mut s = snap();
        s.buttons = link::B_Y;
        let mut st = State::default();
        let p = map(&s, &l, &Options::default(), 0, &mut st, 0);
        assert_eq!(p.buttons, 0x0001, "Y now presses D-pad Up only");
    }

    #[test]
    fn source_cycle_covers_all() {
        let mut s = Source::None;
        for _ in 0..Source::ALL.len() {
            s = s.next();
        }
        assert_eq!(s, Source::None);
        for x in Source::ALL {
            assert_eq!(x.mirrored().mirrored(), x);
            assert_eq!(Source::parse(x.name()), Some(x));
        }
    }
}
