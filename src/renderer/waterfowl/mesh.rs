#![forbid(unsafe_code)]
//! 静态网格只在初始化时构建。用截面勾出背线、前胸、颈部、喙和飞羽。
use super::rig::*;
use bytemuck::{Pod, Zeroable};
use std::f32::consts::TAU;

#[repr(C)]
#[derive(Pod, Zeroable, Clone, Copy)]
pub struct Vertex {
    local: Point,
    second: Point,
    joints: [f32; 3],
    paint: [f32; 3],
}
impl Vertex {
    fn at(j: usize, p: Point, uv: [f32; 2], material: f32) -> Self {
        Self {
            local: p,
            second: p,
            joints: [j as f32, j as f32, 0.],
            paint: [uv[0], uv[1], material],
        }
    }
    fn blend(mut self, j: usize, p: Point, t: f32) -> Self {
        self.second = p;
        self.joints[1] = j as f32;
        self.joints[2] = t;
        self
    }
}
#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
}
impl Mesh {
    fn loft(&mut self, rows: usize, sides: usize, vertex: impl Fn(usize, f32, f32) -> Vertex) {
        let start = self.vertices.len();
        for r in 0..rows {
            for i in 0..sides {
                let (s, c) = (TAU * i as f32 / sides as f32).sin_cos();
                self.vertices.push(vertex(r, c, s));
                if r > 0 {
                    let a = (start + (r - 1) * sides + i) as u16;
                    let b = (start + (r - 1) * sides + (i + 1) % sides) as u16;
                    let n = sides as u16;
                    self.indices.extend([a, b, a + n, b, b + n, a + n]);
                }
            }
        }
    }

    pub fn bird(&mut self, young: bool) {
        let (cx, cy) = if young { (145., 860.) } else { (143., 248.) };
        let paint = |[x, y, _]: Point| [cx + x * 300., cy - y * 300.];
        // 逐截面给出前后位置、腹线、背线和半宽。尾端收成薄扇。
        let body = [
            [-0.455, 0.219, 0.225, 0.006],
            [-0.423, 0.106, 0.203, 0.066],
            [-0.36, -0.01, 0.198, 0.104],
            [-0.28, -0.08, 0.237, 0.145],
            [-0.17, -0.115, 0.277, 0.177],
            [-0.04, -0.14, 0.302, 0.19],
            [0.09, -0.131, 0.299, 0.179],
            [0.205, -0.117, 0.264, 0.162],
            [0.316, -0.084, 0.246, 0.133],
            [0.396, -0.049, 0.216, 0.103],
            [0.448, 0.003, 0.175, 0.062],
            [0.464, 0.060, 0.128, 0.035],
            [0.469, 0.086, 0.089, 0.001],
        ];
        self.loft(body.len(), 18, |i, c, s| {
            let [x, lo, hi, w] = body[i];
            let p = [x, (lo + hi + c * (hi - lo)) * 0.5, w * s];
            let belly_uv = [x * 0.91, 0.035 + (p[1] + 0.14) * 0.57, p[2]];
            Vertex::at(BODY, p, paint(belly_uv), 0.).blend(
                TAIL,
                add(p, [0.25, -0.112, 0.]),
                ((-x - 0.22) / 0.15).clamp(0., 1.),
            )
        });
        let (lower, upper, radius) = if young {
            (0.102, 0.106, 0.138)
        } else {
            (0.14, 0.14, 0.104)
        };
        let neck = [
            (-0.04, 0.139),
            (0.0, 0.127),
            (0.29, 0.098),
            (0.66, 0.077),
            (0.95, 0.065),
            (1.24, 0.067),
            (1.58, 0.086),
            (1.91, 0.078),
        ];
        self.loft(neck.len(), 14, |i, c, s| {
            let (t, r) = neck[i];
            let x = c * r;
            let z = s * r * 0.86;
            let p = [x, t * lower, z];
            let q = [x, (t - 1.) * upper, z];
            let uv = paint([0.285 + 0.63 * x, 0.173 + t * lower, z]);
            let start = Vertex::at(NECK, p, uv, 0.);
            if t < 0.5 {
                start.blend(BODY, add(p, [0.297, 0.18, 0.]), (1. - t * 2.).clamp(0., 1.))
            } else if t < 1.59 {
                start.blend(NAPE, q, ((t - 0.55) * 1.08).clamp(0., 1.))
            } else {
                Vertex::at(NAPE, q, uv, 0.).blend(HEAD, [x, (t - 2.) * upper, z], 0.73)
            }
        });

        let head = [
            [-1., -0.08, 0.04, 0.02],
            [-0.91, -0.54, 0.43, 0.4],
            [-0.65, -0.82, 0.81, 0.71],
            [-0.26, -0.92, 0.976, 0.87],
            [0.18, -0.91, 0.98, 0.88],
            [0.54, -0.80, 0.84, 0.75],
            [0.82, -0.63, 0.58, 0.57],
            [1., -0.39, 0.25, 0.33],
            [1.075, -0.15, -0.12, 0.02],
        ];
        let (hx, hy) = if young { (235., 736.) } else { (242., 105.) };
        let skin = |[x, y, _]: Point| [hx + 300. * x, hy - 300. * y];
        self.loft(head.len(), 18, |i, c, s| {
            let [x, lo, hi, w] = head[i];
            let p = [
                radius * x,
                radius * (lo + hi + c * (hi - lo)) * 0.5,
                radius * w * s,
            ];
            Vertex::at(HEAD, p, skin(p), 0.)
        });
        // 鸭喙从额头向前逐渐变平，喙尖略向下弯。
        let bill = [
            [0.068, 0.018, -0.075, 0.041],
            [0.10, -0.006, -0.079, 0.046],
            [0.135, -0.047, -0.087, 0.041],
            [0.193, -0.071, -0.098, 0.047],
            [0.216, -0.079, -0.099, 0.038],
            [0.23, -0.083, -0.094, 0.011],
            [0.231, -0.092, -0.092, 0.],
        ];
        self.loft(bill.len(), 12, |i, c, s| {
            let [x, hi, lo, w] = bill[i];
            let p = [
                x + if young { 0.016 } else { 0. },
                (hi + lo + c * (hi - lo)) * 0.5,
                w * s,
            ];
            Vertex::at(HEAD, p, skin(p), 1.)
        });
        for (base, side) in [(LEFT, -1.), (RIGHT, 1.)] {
            let eye = if young {
                [0.059, 0.026, 0.109 * side]
            } else {
                [0.046, 0.019, 0.082 * side]
            };
            for (offset, r, mat) in [
                ([0., 0., 0.], if young { 0.020 } else { 0.016 }, 2.),
                ([0.004, 0.006, side * 0.012], 0.005, 3.),
            ] {
                self.loft(7, 10, |i, c, s| {
                    let a = std::f32::consts::PI * i as f32 / 6.;
                    let p = add(
                        add(eye, offset),
                        [r * a.sin() * c, r * a.sin() * s, r * a.cos() * 0.8],
                    );
                    Vertex::at(HEAD, p, [0., 0.], mat)
                });
            }
            self.wing(base, young);
            let foot = [[0., 0.022], [-0.098, 0.012], [-0.14, 0.044], [-0.18, 0.066]];
            self.loft(4, 8, |i, c, s| {
                let [y, w] = foot[i];
                Vertex::at(
                    base + 4,
                    [c * if i < 2 { 0.015 } else { 0.006 }, y, s * w],
                    [0., 0.],
                    4.,
                )
            });
        }
    }

    fn wing(&mut self, base: usize, young: bool) {
        let cy = if young { 803. } else { 202. };
        // 覆羽连接肩、肘与腕；每根初级飞羽从腕部单独伸出，翼尖扇形分开。
        let rows = [
            (0, 0., 0.071),
            (0, 0.44, 0.115),
            (0, 1., 0.122),
            (1, 0.58, 0.107),
            (1, 1., 0.09),
        ];
        self.loft(rows.len(), 12, |i, c, s| {
            let (k, t, r) = rows[i];
            let p = [c * r - 0.033, s * 0.042, 0.];
            let uv = if young {
                [168. + (p[0] - 0.025 * (i as f32)) * 255., cy - 22. * c]
            } else {
                [565. + c * 48., 265. - (i as f32) * 19.]
            };
            Vertex::at(base + k, p, uv, 5.).blend(base + k + 1, p, t)
        });
        for i in 0..10 {
            let f = i as f32 / 9.;
            let span = 0.41 + 0.59 * (f * 1.74).sin();
            self.loft(6, 6, |row, c, s| {
                let t = [0., 0.28, 0.59, 0.84, 0.964, 1.][row];
                let width = [0.028, 0.039, 0.037, 0.024, 0.013, 0.001][row];
                let root = [
                    (f - 0.5) * 0.165 + width * c - 0.027,
                    0.024 * s + f * 0.012,
                    0.,
                ];
                let end = [
                    (f - 0.5) * 0.26 + width * c - 0.034,
                    0.009 * s + f * 0.025,
                    0.,
                ];
                let uv = if young {
                    [184. - t * span * 146., cy + 22. - f * 31. - c * 5.]
                } else {
                    [
                        519. + f * 82. + c * 6. + t * (f * 38. - 19.),
                        190. - t * span * (88. + f * 71.),
                    ]
                };
                Vertex::at(base + 2, root, uv, 5. + (1. - c.abs()) * 0.14).blend(
                    base + 3,
                    end,
                    t * span,
                )
            });
        }
    }
}
