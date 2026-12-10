//! The link to VIper VR: its shared controller block.
//!
//! VIper VR owns the game's only OpenXR session. Its `motion.attach` export hands out the address
//! of a block it fills on its Present thread with the controllers' state (VIper VR's
//! `motion_input.rs` is the writer; this file is the reader and must match its layout). The block
//! is never freed, so the address stays valid; VIper VR only syncs the controllers while this mod
//! keeps writing its heartbeat (`requested_ms`).

use core::sync::atomic::{fence, AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub const BLOCK_MAGIC: u64 = u64::from_le_bytes(*b"VVRCTL01");
pub const BLOCK_ABI: u32 = 1;
/// VIper VR's package name, for `call_export`.
pub const VR_MODULE: &str = "viper_vr";
pub const ATTACH_EXPORT: &str = "motion.attach";

pub const V_HEAD: u32 = 1 << 0;
#[allow(dead_code)] // part of the ABI; grip poses aren't used yet
pub const V_LEFT_GRIP: u32 = 1 << 1;
pub const V_LEFT_AIM: u32 = 1 << 2;
#[allow(dead_code)] // part of the ABI; grip poses aren't used yet
pub const V_RIGHT_GRIP: u32 = 1 << 3;
pub const V_RIGHT_AIM: u32 = 1 << 4;
pub const V_LEFT_ACTIVE: u32 = 1 << 5;
pub const V_RIGHT_ACTIVE: u32 = 1 << 6;
pub const V_FOCUSED: u32 = 1 << 7;

pub const B_A: u32 = 1 << 0;
pub const B_B: u32 = 1 << 1;
pub const B_X: u32 = 1 << 2;
pub const B_Y: u32 = 1 << 3;
pub const B_MENU: u32 = 1 << 4;
pub const B_LEFT_STICK: u32 = 1 << 5;
pub const B_RIGHT_STICK: u32 = 1 << 6;

pub const AX_LEFT_X: usize = 0;
pub const AX_LEFT_Y: usize = 1;
pub const AX_RIGHT_X: usize = 2;
pub const AX_RIGHT_Y: usize = 3;
pub const AX_LEFT_TRIGGER: usize = 4;
pub const AX_LEFT_GRIP: usize = 5;
pub const AX_RIGHT_TRIGGER: usize = 6;
pub const AX_RIGHT_GRIP: usize = 7;
pub const AXES: usize = 8;

pub const P_HEAD: usize = 0;
#[allow(dead_code)] // part of the ABI; grip poses aren't used yet
pub const P_LEFT_GRIP: usize = 1;
pub const P_LEFT_AIM: usize = 2;
#[allow(dead_code)] // part of the ABI; grip poses aren't used yet
pub const P_RIGHT_GRIP: usize = 3;
pub const P_RIGHT_AIM: usize = 4;
pub const POSES: usize = 5;

pub const S_IDLE: u32 = 0;
pub const S_RUNNING: u32 = 1;
pub const S_FAILED: u32 = 2;

pub const DATA_WORDS: usize = 2 + AXES + POSES * 7;

/// Position (metres) + orientation quaternion (x, y, z, w) in VIper VR's LOCAL space
/// (+x right, +y up, -z forward).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub p: [f32; 3],
    pub q: [f32; 4],
}

impl Default for Pose {
    fn default() -> Self {
        Self { p: [0.0; 3], q: [0.0, 0.0, 0.0, 1.0] }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub valid: u32,
    pub buttons: u32,
    pub axes: [f32; AXES],
    pub poses: [Pose; POSES],
}

impl Snapshot {
    pub fn has(&self, v: u32) -> bool {
        self.valid & v == v
    }
}

pub fn decode(w: &[u32; DATA_WORDS]) -> Snapshot {
    let mut s = Snapshot { valid: w[0], buttons: w[1], ..Snapshot::default() };
    for i in 0..AXES {
        s.axes[i] = f32::from_bits(w[2 + i]);
    }
    for k in 0..POSES {
        let base = 2 + AXES + k * 7;
        for i in 0..3 {
            s.poses[k].p[i] = f32::from_bits(w[base + i]);
        }
        for i in 0..4 {
            s.poses[k].q[i] = f32::from_bits(w[base + 3 + i]);
        }
    }
    s
}

#[repr(C)]
pub struct ControllerBlock {
    pub magic: u64,
    pub abi: u32,
    pub size: u32,
    pub seq: AtomicU32,
    pub status: AtomicU32,
    pub frames: AtomicU64,
    pub updated_ms: AtomicU64,
    pub requested_ms: AtomicU64,
    pub data: [AtomicU32; DATA_WORDS],
}

impl ControllerBlock {
    /// Whether the header is one this reader understands.
    pub fn valid_header(&self) -> bool {
        self.magic == BLOCK_MAGIC && self.abi == BLOCK_ABI && self.size as usize == core::mem::size_of::<Self>()
    }

    /// A consistent snapshot (seqlock read), or `None` if writes kept overlapping.
    pub fn read(&self) -> Option<Snapshot> {
        for _ in 0..8 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                core::hint::spin_loop();
                continue;
            }
            let mut w = [0u32; DATA_WORDS];
            for (dst, slot) in w.iter_mut().zip(self.data.iter()) {
                *dst = slot.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return Some(decode(&w));
            }
        }
        None
    }

    /// The snapshot if VIper VR wrote it within `max_age_ms` of `now_ms`.
    pub fn fresh(&self, now_ms: u64, max_age_ms: u64) -> Option<Snapshot> {
        let at = self.updated_ms.load(Ordering::Acquire);
        if at == 0 || now_ms.saturating_sub(at) > max_age_ms {
            return None;
        }
        self.read()
    }

    pub fn heartbeat(&self, now_ms: u64) {
        self.requested_ms.store(now_ms.max(1), Ordering::Release);
    }
}

/// The block's address once attached (0 = none).
static BLOCK: AtomicUsize = AtomicUsize::new(0);

pub fn block() -> Option<&'static ControllerBlock> {
    let p = BLOCK.load(Ordering::Acquire);
    // SAFETY: only addresses that passed `adopt` are stored; VIper VR never frees the block.
    (p != 0).then(|| unsafe { &*(p as *const ControllerBlock) })
}

/// Takes the `motion.attach` result `[abi, address]`; returns whether it was accepted.
pub fn adopt(abi: i64, addr: i64) -> bool {
    if abi != BLOCK_ABI as i64 || addr <= 0 || addr as usize % 8 != 0 {
        return false;
    }
    // SAFETY: an address VIper VR's export returned for this ABI; checked before it is stored.
    let ok = unsafe { &*(addr as usize as *const ControllerBlock) }.valid_header();
    if ok {
        BLOCK.store(addr as usize, Ordering::Release);
    }
    ok
}

pub fn forget() {
    BLOCK.store(0, Ordering::Release);
}

/// Freshness for driving input: older than this and the virtual pad lets go.
pub const INPUT_MAX_AGE_MS: u64 = 250;

#[cfg(test)]
mod tests {
    use super::*;

    fn block_with(s: &[u32; DATA_WORDS]) -> ControllerBlock {
        ControllerBlock {
            magic: BLOCK_MAGIC,
            abi: BLOCK_ABI,
            size: core::mem::size_of::<ControllerBlock>() as u32,
            seq: AtomicU32::new(2),
            status: AtomicU32::new(S_RUNNING),
            frames: AtomicU64::new(1),
            updated_ms: AtomicU64::new(1000),
            requested_ms: AtomicU64::new(0),
            data: core::array::from_fn(|i| AtomicU32::new(s[i])),
        }
    }

    #[test]
    fn layout_matches_viper_vr() {
        // Same numbers as VIper VR's motion_input tests.
        assert_eq!(DATA_WORDS, 45);
        assert_eq!(core::mem::size_of::<ControllerBlock>(), 48 + DATA_WORDS * 4 + 4);
        assert_eq!(core::mem::offset_of!(ControllerBlock, requested_ms), 40);
        assert_eq!(core::mem::offset_of!(ControllerBlock, data), 48);
    }

    #[test]
    fn decodes_and_checks_freshness() {
        let mut w = [0u32; DATA_WORDS];
        w[0] = V_HEAD | V_RIGHT_AIM;
        w[1] = B_A;
        w[2 + AX_RIGHT_TRIGGER] = 0.75f32.to_bits();
        let head_w = 2 + AXES + P_HEAD * 7 + 6;
        w[head_w] = 1.0f32.to_bits();
        let b = block_with(&w);
        assert!(b.valid_header());
        let s = b.fresh(1000 + INPUT_MAX_AGE_MS, INPUT_MAX_AGE_MS).unwrap();
        assert!(s.has(V_HEAD | V_RIGHT_AIM));
        assert_eq!(s.buttons, B_A);
        assert_eq!(s.axes[AX_RIGHT_TRIGGER], 0.75);
        assert_eq!(s.poses[P_HEAD].q[3], 1.0);
        assert!(b.fresh(1001 + INPUT_MAX_AGE_MS, INPUT_MAX_AGE_MS).is_none());
        // A write in progress (odd seq) never reads.
        b.seq.store(3, Ordering::Release);
        assert!(b.read().is_none());
    }

    #[test]
    fn adopt_refuses_wrong_abi_and_bad_header() {
        let mut w = [0u32; DATA_WORDS];
        w[0] = 0;
        let b = Box::new(block_with(&w));
        let addr = &*b as *const ControllerBlock as i64;
        assert!(!adopt(2, addr));
        assert!(!adopt(1, 0));
        assert!(adopt(1, addr));
        assert!(block().is_some());
        forget();
        let mut bad = block_with(&w);
        bad.magic = 0;
        assert!(!adopt(1, &bad as *const ControllerBlock as i64));
        assert!(block().is_none());
    }
}
