#![forbid(unsafe_code)]
//! 鸭身局部坐标以体长为单位，X 指向喙，Y 向上，Z 指向右翅。
use crate::scene::ducks::Duck;
use bytemuck::{Pod, Zeroable};
use std::f32::consts::TAU;

pub const BODY: usize = 0;
pub const TAIL: usize = 1;
pub const NECK: usize = 2;
pub const NAPE: usize = 3;
pub const HEAD: usize = 4;
pub const LEFT: usize = 5;
pub const RIGHT: usize = LEFT + 5;
const COUNT: usize = RIGHT + 5;

pub type Point = [f32; 3];
pub fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn scale(a: Point, t: f32) -> Point {
    a.map(|x| x * t)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Joint {
    x: [f32; 4],
    y: [f32; 4],
    z: [f32; 4],
}
impl Joint {
    fn new(p: Point, pitch: f32, yaw: f32, roll: f32) -> Self {
        let (s, c) = yaw.sin_cos();
        let (t, u) = pitch.sin_cos();
        let (v, w) = roll.sin_cos();
        Self {
            x: [c * u, -c * t * w + s * v, -c * t * v - s * w, p[0]],
            y: [t, u * w, u * v, p[1]],
            z: [s * u, -s * t * w - c * v, -s * t * v + c * w, p[2]],
        }
    }
    fn point(self, [x, y, z]: Point) -> Point {
        [self.x, self.y, self.z].map(|r| r[0] * x + r[1] * y + r[2] * z + r[3])
    }
    fn child(self, local: Self) -> Self {
        let row = |r: [f32; 4]| {
            std::array::from_fn(|i| {
                r[0] * local.x[i]
                    + r[1] * local.y[i]
                    + r[2] * local.z[i]
                    + if i == 3 { r[3] } else { 0.0 }
            })
        };
        Self {
            x: row(self.x),
            y: row(self.y),
            z: row(self.z),
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Skeleton {
    pub bones: [Joint; COUNT],
    pub tile: [f32; 4],
}

impl Skeleton {
    pub fn animate(b: &Duck, slot: usize) -> Self {
        let young = b.size < 0.1;
        let phase = b.beat * TAU;
        let open = b.spread * b.spread * (3.0 - 2.0 * b.spread);
        let lift = (b.altitude * 14.0).min(1.0);
        let bob = 0.009 * b.stroke.sin() + 0.004 * (2.0 * b.stroke).sin();
        let pitch = 0.023 * b.stroke.cos() - 0.14 * b.dip
            + open * (0.085 + 0.14 * lift - 0.045 * phase.sin());
        let roll = 0.039 * b.stroke.sin() + 0.085 * b.lead;
        let body = Joint::new(
            [0.0, bob + open * (0.035 - 0.021 * phase.cos()), 0.0],
            pitch,
            b.yaw,
            roll,
        );
        let mut bones = [body; COUNT];
        bones[TAIL] = body.child(Joint::new(
            [-0.25, 0.112, 0.0],
            0.055 * (b.stroke - 0.9).sin() - 0.18 * b.dip,
            -b.lead * 0.31,
            0.0,
        ));

        // 两段颈骨长度恒定。头部抵消躯干的一部分俯仰，视线领先于转弯。
        let turn = (b.lead + b.glance * 0.63) * (1.0 - open);
        let reach = b.dip * (1.0 - open);
        let alert = b.attention * (1.0 - open);
        let base = [0.295, if young { 0.179 } else { 0.193 }, 0.0];
        let lower = if young { 0.102 } else { 0.14 };
        let upper = if young { 0.106 } else { 0.14 };
        let a = mix(
            0.16 + 0.055 * b.stroke.sin() - 1.74 * reach + 0.05 * alert,
            -1.13,
            open,
        );
        let c = mix(
            -0.365 - 0.07 * b.stroke.cos() - 1.43 * reach + 0.22 * alert,
            -1.41,
            open,
        );
        let root = Joint::new(base, a, turn * 0.42, 0.0);
        let elbow = root.point([0.0, lower, 0.0]);
        let top = Joint::new(elbow, c, turn * 0.79, 0.0);
        let skull = top.point([0.0, upper, 0.0]);
        bones[NECK] = body.child(root);
        bones[NAPE] = body.child(top);
        let look = -0.72 * reach + 0.14 * alert + 0.041 * (b.stroke - 0.58).sin() - 0.53 * pitch
            + 0.17 * open;
        bones[HEAD] = body.child(Joint::new(skull, look, turn, -0.58 * roll));

        for (start, side) in [(LEFT, -1.0), (RIGHT, 1.0)] {
            // 翼根带动肘、腕，腕部在换向时滞后。收翼时肘向后，腕折回胸侧。
            let shoulder = [0.108, 0.186, side * 0.117];
            let length = if young { 0.77 } else { 1.0 };
            let flap = |lag: f32| open * (0.25 + 0.91 * (phase - lag).cos());
            let segment = |yaw: f32, angle: f32, d: f32| {
                let (s, c) = yaw.sin_cos();
                let (v, w) = angle.sin_cos();
                scale([-s, c * v, side * c * w], length * d)
            };
            let elbow = add(shoulder, segment(mix(1.39, 0.20, open), flap(0.0), 0.208));
            let wrist = add(elbow, segment(mix(-1.41, -0.29, open), flap(0.29), 0.196));
            let tip = add(
                wrist,
                segment(
                    mix(1.855, 0.22 + 0.16 * (phase - 0.6).sin(), open),
                    flap(0.58),
                    0.475,
                ),
            );
            // 翼面弦向从背部折叠姿态逐步展开；每个关节独立控制一排飞羽。
            for (i, p) in [shoulder, elbow, wrist, tip].into_iter().enumerate() {
                let twist = mix(
                    [0.42, 0.48, 1.14, 1.42][i],
                    0.08 + 0.14 * (phase - 0.2 * i as f32).sin(),
                    open,
                );
                let bank =
                    (flap(0.17 * i as f32) - [0.32, 0.65, 0.74, 1.18][i] * (1.0 - open)) * side;
                let tilt = Joint::new(p, 0.0, 0.0, bank);
                let mut chord = Joint::new([0.0; 3], twist, 0.0, 0.0);
                // 展开相互覆盖的羽片。只展开弦向的羽扇，骨骼不伸缩。
                let fan = 1.0 + [0.4, 0.59, 0.82, 0.53][i] * open;
                chord.x[0] *= fan;
                chord.y[0] *= fan;
                bones[start + i] = body.child(tilt.child(chord));
            }
            // 蹼相差半个划水周期，离水后逐渐向尾羽下方收拢。
            let paddle = side * (b.stroke - 0.45).sin();
            bones[start + 4] = body.child(Joint::new(
                [-0.073, -0.044, side * 0.082],
                mix(-0.27 + paddle * 0.71, -1.14, lift),
                side * 0.12,
                0.0,
            ));
        }
        // 左边一块大图，右边三个小格，与画面中的体长比例接近。
        let tile = if slot == 0 {
            [0., 0., 0.75, 1.]
        } else {
            [0.75, (slot - 1) as f32 / 3., 0.25, 1. / 3.]
        };
        Self { bones, tile }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::ducks::Flock;

    fn distance(a: Point, b: Point) -> f32 {
        let [x, y, z] = add(a, scale(b, -1.));
        x.hypot(y).hypot(z)
    }

    #[test]
    fn neck_and_wings_stay_connected_through_dips_and_takeoff() {
        for (i, mut duck) in Flock::new(42).birds.into_iter().enumerate() {
            let lengths = if i == 0 { [0.14, 0.14] } else { [0.102, 0.106] };
            let mut last = None;
            for step in 0..=1000 {
                let t = step as f32 / 1000.;
                duck.dip = (TAU * t).sin().max(0.);
                duck.yaw = TAU * t;
                duck.spread = ((t - 0.5) * 4.).clamp(0., 1.);
                duck.beat = (t * 4.).fract();
                let pose = Skeleton::animate(&duck, i);
                let p = pose.bones.map(|j| j.point([0.; 3]));
                for k in [NECK, NAPE] {
                    assert!((distance(p[k], p[k + 1]) - lengths[k - NECK]).abs() < 1e-5);
                }
                for start in [LEFT, RIGHT] {
                    for (j, len) in [0.208, 0.196, 0.475].into_iter().enumerate() {
                        let k = start + j;
                        let expected = len * if i == 0 { 1. } else { 0.77 };
                        assert!((distance(p[k], p[k + 1]) - expected).abs() < 1e-5);
                    }
                }
                if let Some(previous) = last {
                    for (a, b) in p.into_iter().zip(previous) {
                        assert!(distance(a, b) < 0.043);
                    }
                }
                last = Some(p);
            }
        }
    }

    #[test]
    fn a_finished_wingbeat_has_no_reset_jump() {
        let mut duck = Flock::new(41).birds[0];
        duck.spread = 1.;
        let a = Skeleton::animate(&duck, 0);
        duck.beat = 1.;
        let b = Skeleton::animate(&duck, 0);
        for (a, b) in a.bones.into_iter().zip(b.bones) {
            for p in [[0.; 3], [0.18, 0.13, 0.11]] {
                assert!(distance(a.point(p), b.point(p)) < 1e-5);
            }
        }
    }
}
