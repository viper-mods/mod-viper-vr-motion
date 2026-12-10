//! The virtual Xbox controller: the controllers' mapped state merged into what the game's runtime
//! reads from XInput.
//!
//! The runtime that hosts the game reads controllers with `XInputGetState`. This module swaps that
//! import (and `XInputGetStateEx`, ordinal 100) in every loaded module's import table for a
//! function that calls the real one and merges the motion controllers into controller 1. Only an
//! 8-byte pointer in an import table changes, no code; unloading the mod puts the original back.
//! A real controller keeps working alongside (buttons combine, the stronger stick wins), and other
//! mods that read the game's input (Keyboard & Mouse) see it as a real controller.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::mapping::Pad;

/// `XINPUT_STATE`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XInputState {
    pub packet: u32,
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;

fn stronger(a: i16, b: i16) -> i16 {
    if b.unsigned_abs() > a.unsigned_abs() {
        b
    } else {
        a
    }
}

/// Merges `pad` into the real controller's result. `real` is `None` when no controller 1 is
/// connected. `packet_bump` changes whenever the virtual state does, so the packet number moves.
pub fn merge(real: Option<XInputState>, pad: &Pad, packet_bump: u32) -> XInputState {
    let mut s = real.unwrap_or_default();
    s.buttons |= pad.buttons;
    s.lt = s.lt.max(pad.lt);
    s.rt = s.rt.max(pad.rt);
    s.lx = stronger(s.lx, pad.lx);
    s.ly = stronger(s.ly, pad.ly);
    s.rx = stronger(s.rx, pad.rx);
    s.ry = stronger(s.ry, pad.ry);
    s.packet = s.packet.wrapping_add(packet_bump);
    s
}

/// Bumped every time the virtual state changes.
pub struct PacketCounter {
    last: AtomicU32,
    hash: AtomicU32,
}

impl PacketCounter {
    pub const fn new() -> Self {
        Self { last: AtomicU32::new(0), hash: AtomicU32::new(0) }
    }

    pub fn bump_for(&self, pad: &Pad) -> u32 {
        let h = (pad.buttons as u32)
            ^ ((pad.lt as u32) << 16)
            ^ ((pad.rt as u32) << 24)
            ^ (pad.lx as u16 as u32).rotate_left(3)
            ^ (pad.ly as u16 as u32).rotate_left(9)
            ^ (pad.rx as u16 as u32).rotate_left(15)
            ^ (pad.ry as u16 as u32).rotate_left(21);
        if self.hash.swap(h, Ordering::AcqRel) != h {
            self.last.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            self.last.load(Ordering::Acquire)
        }
    }
}

/// Whether an import entry is one we take: by name, or ordinal 2 (`XInputGetState`) / 100
/// (`XInputGetStateEx`). Returns which (0 = plain, 1 = Ex).
pub fn wanted_import(name: Option<&[u8]>, ordinal: Option<u16>) -> Option<usize> {
    match (name, ordinal) {
        (Some(b"XInputGetState"), _) => Some(0),
        (Some(b"XInputGetStateEx"), _) => Some(1),
        (None, Some(2)) => Some(0),
        (None, Some(100)) => Some(1),
        _ => None,
    }
}

/// Whether an imported DLL name is an XInput one (`xinput1_4.dll`, `XINPUT9_1_0.dll`, ...).
pub fn is_xinput_dll(name: &[u8]) -> bool {
    name.len() >= 6 && name[..6].eq_ignore_ascii_case(b"xinput")
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub use imp::{install, set_source, uninstall};

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use alloc::vec::Vec;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use viper::host::Mutex;

    type GetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    /// The real functions (plain, Ex), as found in the first patched slot.
    static ORIG: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    /// `fn(now_ms) -> Option<Pad>`: what controller 1 gets from the motion controllers now.
    static SOURCE: AtomicUsize = AtomicUsize::new(0);
    static PACKETS: PacketCounter = PacketCounter::new();
    /// Patched slots: (slot address, original pointer).
    static SLOTS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

    const PAGE_READWRITE: u32 = 0x04;

    pub fn set_source(f: fn(u64) -> Option<Pad>) {
        SOURCE.store(f as *const () as usize, Ordering::Release);
    }

    unsafe fn hooked(kind: usize, user: u32, out: *mut XInputState) -> u32 {
        let orig = ORIG[kind].load(Ordering::Acquire);
        let real_rc = if orig != 0 {
            let f: GetStateFn = core::mem::transmute(orig);
            f(user, out)
        } else {
            ERROR_DEVICE_NOT_CONNECTED
        };
        if user != 0 || out.is_null() {
            return real_rc;
        }
        let src = SOURCE.load(Ordering::Acquire);
        if src == 0 {
            return real_rc;
        }
        let source: fn(u64) -> Option<Pad> = core::mem::transmute(src);
        let Some(pad) = source(viper_rt::sys::now_ms()) else { return real_rc };
        let real = (real_rc == ERROR_SUCCESS).then(|| *out);
        *out = merge(real, &pad, PACKETS.bump_for(&pad));
        ERROR_SUCCESS
    }

    unsafe extern "system" fn hooked_plain(user: u32, out: *mut XInputState) -> u32 {
        hooked(0, user, out)
    }

    unsafe extern "system" fn hooked_ex(user: u32, out: *mut XInputState) -> u32 {
        hooked(1, user, out)
    }

    fn replacement(kind: usize) -> usize {
        if kind == 0 {
            hooked_plain as *const () as usize
        } else {
            hooked_ex as *const () as usize
        }
    }

    /// The loaded modules' bases (PEB loader list, load order).
    unsafe fn modules() -> Vec<usize> {
        let peb: usize;
        core::arch::asm!("mov {}, gs:[0x60]", out(reg) peb, options(nostack, readonly, preserves_flags));
        let mut out = Vec::new();
        if peb == 0 {
            return out;
        }
        let ldr = *((peb + 0x18) as *const usize);
        if ldr == 0 {
            return out;
        }
        // InLoadOrderModuleList at Ldr+0x10; entries start with that link; DllBase at +0x30.
        let head = ldr + 0x10;
        let mut link = *(head as *const usize);
        let mut guard = 0;
        while link != 0 && link != head && guard < 1024 {
            let base = *((link + 0x30) as *const usize);
            if base != 0 {
                out.push(base);
            }
            link = *(link as *const usize);
            guard += 1;
        }
        out
    }

    unsafe fn cstr<'a>(p: usize, max: usize) -> &'a [u8] {
        let s = core::slice::from_raw_parts(p as *const u8, max);
        let n = s.iter().position(|&b| b == 0).unwrap_or(max);
        &s[..n]
    }

    /// Import slots in `base` that `wanted_import` takes: (slot address, kind).
    unsafe fn xinput_slots(base: usize) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        if *(base as *const u16) != 0x5A4D {
            return found;
        }
        let nt = base + *((base + 0x3C) as *const u32) as usize;
        if *(nt as *const u32) != 0x0000_4550 || *((nt + 0x18) as *const u16) != 0x20B {
            return found;
        }
        let opt = nt + 0x18;
        let size_of_image = *((opt + 0x38) as *const u32) as usize;
        // DataDirectory[1] (imports) at OptionalHeader+0x78.
        let imp_rva = *((opt + 0x78) as *const u32) as usize;
        let imp_size = *((opt + 0x7C) as *const u32) as usize;
        if imp_rva == 0 || imp_size == 0 || imp_rva >= size_of_image {
            return found;
        }
        let in_image = |rva: usize| rva != 0 && rva < size_of_image;
        let mut d = base + imp_rva;
        for _ in 0..4096 {
            let int_rva = *(d as *const u32) as usize;
            let name_rva = *((d + 12) as *const u32) as usize;
            let iat_rva = *((d + 16) as *const u32) as usize;
            if name_rva == 0 && iat_rva == 0 {
                break;
            }
            if in_image(name_rva) && in_image(iat_rva) && is_xinput_dll(cstr(base + name_rva, 64)) {
                // Names come from the INT (the IAT holds addresses once bound); without one, skip.
                if in_image(int_rva) {
                    for i in 0..1024usize {
                        let ent = *((base + int_rva + i * 8) as *const u64);
                        if ent == 0 {
                            break;
                        }
                        let (name, ordinal) = if ent & (1 << 63) != 0 {
                            (None, Some((ent & 0xFFFF) as u16))
                        } else {
                            let hint_rva = (ent & 0x7FFF_FFFF) as usize;
                            if !in_image(hint_rva) {
                                continue;
                            }
                            (Some(cstr(base + hint_rva + 2, 64)), None)
                        };
                        if let Some(kind) = wanted_import(name, ordinal) {
                            found.push((base + iat_rva + i * 8, kind));
                        }
                    }
                }
            }
            d += 20;
        }
        found
    }

    unsafe fn write_slot(slot: usize, value: usize) -> bool {
        let Some(api) = viper::host::api() else { return false };
        let mut old = 0u32;
        if (api.virtual_protect)(slot as *const c_void, 8, PAGE_READWRITE, &mut old) == 0 {
            return false;
        }
        (*(slot as *const AtomicUsize)).store(value, Ordering::Release);
        let mut unused = 0u32;
        (api.virtual_protect)(slot as *const c_void, 8, old, &mut unused);
        true
    }

    /// Swaps every XInput state import in the process. Returns how many slots are now ours.
    pub fn install() -> usize {
        let mut slots = SLOTS.lock();
        let own = [hooked_plain as *const () as usize, hooked_ex as *const () as usize];
        // SAFETY: walks loaded PE images through their own headers; slots are 8-byte IAT entries.
        unsafe {
            for base in modules() {
                for (slot, kind) in xinput_slots(base) {
                    let cur = (*(slot as *const AtomicUsize)).load(Ordering::Acquire);
                    if cur == 0 || own.contains(&cur) || slots.iter().any(|&(s, _)| s == slot) {
                        continue;
                    }
                    // Keep the first original per kind; every slot calls through it.
                    let _ = ORIG[kind].compare_exchange(0, cur, Ordering::AcqRel, Ordering::Acquire);
                    if write_slot(slot, replacement(kind)) {
                        slots.push((slot, cur));
                    }
                }
            }
        }
        slots.len()
    }

    /// Puts every original pointer back.
    pub fn uninstall() {
        SOURCE.store(0, Ordering::Release);
        let mut slots = SLOTS.lock();
        for (slot, orig) in slots.drain(..) {
            // SAFETY: a slot we patched, still in its (loaded) module.
            unsafe {
                let cur = (*(slot as *const AtomicUsize)).load(Ordering::Acquire);
                if cur == hooked_plain as *const () as usize || cur == hooked_ex as *const () as usize {
                    write_slot(slot, orig);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_xinput_state() {
        assert_eq!(core::mem::size_of::<XInputState>(), 16);
    }

    #[test]
    fn merge_combines_with_a_real_pad() {
        let real = XInputState { packet: 10, buttons: 0x1000, lt: 50, rt: 0, lx: 1000, ly: -20000, rx: 0, ry: 0 };
        let pad = Pad { buttons: 0x0200, lt: 10, rt: 255, lx: -30000, ly: 100, rx: 5, ry: 0 };
        let m = merge(Some(real), &pad, 3);
        assert_eq!(m.packet, 13);
        assert_eq!(m.buttons, 0x1200);
        assert_eq!((m.lt, m.rt), (50, 255));
        assert_eq!((m.lx, m.ly, m.rx, m.ry), (-30000, -20000, 5, 0));
        // No real controller: the virtual one alone.
        let m = merge(None, &pad, 1);
        assert_eq!((m.buttons, m.packet, m.lx), (0x0200, 1, -30000));
    }

    #[test]
    fn packet_moves_only_on_change() {
        let c = PacketCounter::new();
        let a = Pad { buttons: 1, ..Pad::default() };
        let b = Pad { buttons: 2, ..Pad::default() };
        let p1 = c.bump_for(&a);
        assert_eq!(c.bump_for(&a), p1);
        let p2 = c.bump_for(&b);
        assert_ne!(p2, p1);
    }

    #[test]
    fn import_matching() {
        assert_eq!(wanted_import(Some(b"XInputGetState"), None), Some(0));
        assert_eq!(wanted_import(Some(b"XInputGetStateEx"), None), Some(1));
        assert_eq!(wanted_import(None, Some(2)), Some(0));
        assert_eq!(wanted_import(None, Some(100)), Some(1));
        assert_eq!(wanted_import(Some(b"XInputSetState"), None), None);
        assert_eq!(wanted_import(None, Some(3)), None);
        assert!(is_xinput_dll(b"xinput1_4.dll"));
        assert!(is_xinput_dll(b"XINPUT9_1_0.dll"));
        assert!(!is_xinput_dll(b"kernel32.dll"));
    }
}
