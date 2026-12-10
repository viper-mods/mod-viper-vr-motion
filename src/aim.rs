//! Hand aim: where the aiming controller points, in the game world.
//!
//! VIper VR turns the game camera with your head, so the picture you see is the game camera. The
//! controller's aim ray is taken relative to the head (both come from the same OpenXR frame) and
//! then placed on the game camera: what you point at in the headset is what the ray hits in the
//! world. Recentering and the head-look sensitivity don't matter, as long as the camera follows
//! the head one to one.
//!
//! OpenXR: +x right, +y up, -z forward. Camera frame: right, forward, up. World: x east, y north,
//! z up (`viper::math`).

use viper_rt::math::{basis_of, Rotation, Vec3};

use crate::link::Pose;

/// Rotates `v` by unit quaternion `q` (x, y, z, w).
pub fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [qx, qy, qz, qw] = q;
    // t = 2 * cross(q.xyz, v); v' = v + w * t + cross(q.xyz, t)
    let tx = 2.0 * (qy * v[2] - qz * v[1]);
    let ty = 2.0 * (qz * v[0] - qx * v[2]);
    let tz = 2.0 * (qx * v[1] - qy * v[0]);
    [
        v[0] + qw * tx + (qy * tz - qz * ty),
        v[1] + qw * ty + (qz * tx - qx * tz),
        v[2] + qw * tz + (qx * ty - qy * tx),
    ]
}

pub fn conjugate(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Normalises a quaternion; `None` if it is degenerate or not finite.
pub fn normalized(q: [f32; 4]) -> Option<[f32; 4]> {
    let n = libm::sqrtf(q.iter().map(|c| c * c).sum());
    if !n.is_finite() || n < 1e-4 {
        return None;
    }
    Some([q[0] / n, q[1] / n, q[2] / n, q[3] / n])
}

/// An OpenXR head-relative vector as (right, forward, up).
fn to_camera_frame(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[2], v[1]]
}

/// The hand's aim ray relative to the head, in the camera frame: (origin offset, unit direction).
pub fn hand_ray_in_head(head: Pose, hand: Pose) -> Option<([f32; 3], [f32; 3])> {
    let qh = normalized(head.q)?;
    let qa = normalized(hand.q)?;
    let inv = conjugate(qh);
    let fwd = rotate(qa, [0.0, 0.0, -1.0]);
    let dir = rotate(inv, fwd);
    let rel = [hand.p[0] - head.p[0], hand.p[1] - head.p[1], hand.p[2] - head.p[2]];
    let off = rotate(inv, rel);
    if !off.iter().chain(dir.iter()).all(|c| c.is_finite()) {
        return None;
    }
    Some((to_camera_frame(off), to_camera_frame(dir)))
}

fn place(rows: &[Vec3; 3], v: [f32; 3]) -> Vec3 {
    rows[0] * v[0] + rows[1] * v[1] + rows[2] * v[2]
}

/// The world ray (origin, unit direction) of the hand, given the game camera that shows the head.
pub fn world_ray(cam_pos: Vec3, cam_rot: Rotation, head: Pose, hand: Pose) -> Option<(Vec3, Vec3)> {
    let (off, dir) = hand_ray_in_head(head, hand)?;
    let rows = basis_of(cam_rot);
    let origin = cam_pos + place(&rows, off);
    let d = place(&rows, dir);
    let len = d.length();
    if !(len > 1e-4) || !origin.is_finite() {
        return None;
    }
    Some((origin, d * (1.0 / len)))
}

/// The point the gun aims at: `range` metres along the hand's ray.
pub fn aim_target(cam_pos: Vec3, cam_rot: Rotation, head: Pose, hand: Pose, range: f32) -> Option<Vec3> {
    let (o, d) = world_ray(cam_pos, cam_rot, head, hand)?;
    Some(o + d * range)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::FRAC_PI_2;

    fn yaw_q(rad: f32) -> [f32; 4] {
        // About +y (OpenXR up): positive turns left (from -z toward -x).
        [0.0, libm::sinf(rad / 2.0), 0.0, libm::cosf(rad / 2.0)]
    }

    fn pitch_q(rad: f32) -> [f32; 4] {
        // About +x: positive tilts -z up toward +y.
        [libm::sinf(rad / 2.0), 0.0, 0.0, libm::cosf(rad / 2.0)]
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn rotate_quarter_turns() {
        let v = rotate(yaw_q(FRAC_PI_2), [0.0, 0.0, -1.0]);
        assert!((v[0] + 1.0).abs() < 1e-5 && v[2].abs() < 1e-5, "{v:?}");
        let v = rotate(pitch_q(FRAC_PI_2), [0.0, 0.0, -1.0]);
        assert!((v[1] - 1.0).abs() < 1e-5, "{v:?}");
    }

    #[test]
    fn hand_pointing_where_head_looks_hits_screen_centre() {
        // Camera at origin looking north. Head looks forward, hand 30 cm right, 40 cm down,
        // pointing forward too.
        let head = Pose { p: [0.0, 1.6, 0.0], q: [0.0, 0.0, 0.0, 1.0] };
        let hand = Pose { p: [0.3, 1.2, -0.2], q: [0.0, 0.0, 0.0, 1.0] };
        let (o, d) = world_ray(Vec3::ZERO, Rotation::default(), head, hand).unwrap();
        assert!(close(o, Vec3::new(0.3, 0.2, -0.4)), "{o:?}");
        assert!(close(d, Vec3::new(0.0, 1.0, 0.0)), "{d:?}");
    }

    #[test]
    fn head_turn_cancels_out() {
        // Head and hand both turned 90 deg left in the room: relative to the head the hand still
        // points straight ahead, so the ray follows the camera (which follows the head).
        let head = Pose { p: [0.0, 1.6, 0.0], q: yaw_q(FRAC_PI_2) };
        let hand = Pose { p: [-0.5, 1.6, 0.0], q: yaw_q(FRAC_PI_2) };
        let cam = Rotation { pitch: 0.0, roll: 0.0, yaw: 0.7 };
        let (o, d) = world_ray(Vec3::new(10.0, 20.0, 5.0), cam, head, hand).unwrap();
        let fwd = viper_rt::math::look_direction(cam);
        assert!(close(d, fwd), "{d:?} vs {fwd:?}");
        // 0.5 m in front of the head.
        assert!(close(o, Vec3::new(10.0, 20.0, 5.0) + fwd * 0.5), "{o:?}");
    }

    #[test]
    fn hand_turned_right_aims_right_of_camera() {
        let head = Pose::default();
        let hand = Pose { p: [0.0; 3], q: yaw_q(-FRAC_PI_2) };
        // Camera facing north: right is east (+x).
        let (_, d) = world_ray(Vec3::ZERO, Rotation::default(), head, hand).unwrap();
        assert!(close(d, Vec3::new(1.0, 0.0, 0.0)), "{d:?}");
        // Camera facing east (yaw -pi/2): right is south.
        let cam = Rotation { pitch: 0.0, roll: 0.0, yaw: -FRAC_PI_2 };
        let (_, d) = world_ray(Vec3::ZERO, cam, head, hand).unwrap();
        assert!(close(d, Vec3::new(0.0, -1.0, 0.0)), "{d:?}");
    }

    #[test]
    fn hand_tilted_up_aims_up_and_target_is_at_range() {
        let head = Pose::default();
        let hand = Pose { p: [0.0; 3], q: pitch_q(0.5) };
        let t = aim_target(Vec3::ZERO, Rotation::default(), head, hand, 50.0).unwrap();
        assert!((t.length() - 50.0).abs() < 1e-2);
        assert!((libm::atan2f(t.z, t.y) - 0.5).abs() < 1e-3, "{t:?}");
    }

    #[test]
    fn degenerate_poses_are_refused() {
        let bad = Pose { p: [0.0; 3], q: [0.0; 4] };
        assert!(world_ray(Vec3::ZERO, Rotation::default(), Pose::default(), bad).is_none());
        let nan = Pose { p: [f32::NAN, 0.0, 0.0], q: [0.0, 0.0, 0.0, 1.0] };
        assert!(world_ray(Vec3::ZERO, Rotation::default(), Pose::default(), nan).is_none());
    }
}
