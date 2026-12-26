#![forbid(unsafe_code)]
//! 每个枝节从父节点末端长出，保持长度，风和触碰只改变关节角。
const LIMBS: [(usize, f32, f32, f32); 9] = [
    // 父节点、相对位移和末端半径。坐标以屏高为单位。
    (0, 0.092, -0.142, 0.026),
    (1, 0.052, -0.136, 0.019),
    (2, 0.134, -0.071, 0.014),
    (3, 0.086, -0.084, 0.008),
    (4, 0.118, -0.035, 0.003),
    (3, 0.118, 0.012, 0.004),
    (2, -0.026, -0.107, 0.009),
    (7, 0.058, -0.089, 0.003),
    (1, 0.111, -0.037, 0.004),
];
pub const COUNT: usize = LIMBS.len();
pub const TIPS: [usize; 4] = [5, 6, 8, 9];

#[derive(Clone, Copy)]
pub struct Tree {
    pub joints: [[f32; 4]; COUNT + 1],
}

impl Tree {
    pub fn pose(side: usize, aspect: f32, time: f32, wind: f32, impulse: f32) -> Self {
        let mut joints = [[0.0; 4]; COUNT + 1];
        let dir = if side == 0 { 1.0 } else { -1.0 };
        let scale = if side == 0 { 0.89 } else { 1.0 };
        let root = if side == 0 {
            [-0.058 / aspect, 0.436]
        } else {
            [1.0 + 0.059 / aspect, 0.514]
        };
        joints[0] = [root[0], root[1], 0.044, 0.0];
        for (i, (parent, x, y, r)) in LIMBS.into_iter().enumerate() {
            let [px, py, _, base] = joints[parent];
            let gust = super::wind::canopy(time, root[0], i);
            let flex = 0.012 + 0.054 * (1.0 - r / 0.026);
            let a = base + flex * (wind * gust + impulse);
            let (s, c) = a.sin_cos();
            joints[i + 1] = [
                px + (x * dir * c - y * s) * scale / aspect,
                py + (y * c + x * dir * s) * scale,
                r * scale,
                a,
            ];
        }
        Self { joints }
    }

    pub fn segment(&self, index: usize) -> [f32; 4] {
        let a = self.joints[LIMBS[index].0];
        let b = self.joints[index + 1];
        [a[0], a[1], b[0], b[1]]
    }

    pub fn thickness(&self, index: usize) -> [f32; 4] {
        let end = self.joints[index + 1][2];
        let start = self.joints[LIMBS[index].0][2].min(end * 2.2);
        [start, end, 0.0, 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roots_stay_fixed_and_sway_preserves_bone_lengths() {
        for side in 0..2 {
            let a = Tree::pose(side, 1.78, 0.0, 0.0, 0.0);
            let b = Tree::pose(side, 1.78, 1.1, 0.88, 0.0);
            assert_eq!(a.joints[0], b.joints[0]);
            assert!((a.joints[5][0] - b.joints[5][0]).abs() > 0.002);
            for i in 0..COUNT {
                let len = |[x, y, u, v]: [f32; 4]| ((x - u) * 1.78).hypot(y - v);
                assert!((len(a.segment(i)) - len(b.segment(i))).abs() < 1e-6);
            }
        }
    }
}
