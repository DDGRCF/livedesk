#![forbid(unsafe_code)]
pub(crate) mod ducks;
mod fish;
mod garden;
pub mod time_of_day;
pub mod tree;
pub(crate) mod wind;

use crate::config::Config;
use ducks::Flock;
use fish::Fish;
use garden::Garden;
use wind::WindState;

pub const BANK: f32 = 0.59;
pub const BRANCHES: [(f32, f32, f32); 10] = [
    (0.21, -0.06, 0.27),
    (0.37, -0.034, 0.29),
    (0.51, -0.09, 0.29),
    (0.69, -0.02, 0.37),
    (0.83, -0.08, 0.36),
    (0.12, -0.09, 0.43),
    (0.95, -0.09, 0.53),
    (0.038, -0.04, 0.49),
    (0.77, -0.15, 0.34),
    (0.995, -0.034, 0.54),
];

pub struct Pond {
    wind: WindState,
    pub fish: [Fish; 5],
    pub time: f32,
    elapsed: f64,
    pub breeze: f32,
    pub offset: [f32; 2],
    pub garden: Garden,
    pub touch: f32,
    pub flock: Flock,
    pub scatter: [f32; 4],
    cursor: [f32; 2],
    tree_bend: [[f32; 2]; 2],
    springs: [[f32; 2]; BRANCHES.len()],
}

impl Default for Pond {
    fn default() -> Self {
        Self {
            wind: WindState::new(),
            fish: Fish::school(),
            time: 0.0,
            elapsed: 0.0,
            breeze: 0.0,
            offset: [0.0; 2],
            garden: Garden::default(),
            touch: 0.0,
            flock: Flock::new(92831),
            scatter: [0.0; 4],
            cursor: [0.5; 2],
            tree_bend: [[0.0; 2]; 2],
            springs: [[0.0; 2]; BRANCHES.len()],
        }
    }
}

impl Pond {
    pub fn live() -> Self {
        let mut pond = Self {
            garden: Garden::load(),
            flock: Flock::new(chrono::Local::now().timestamp_subsec_nanos()),
            ..Self::default()
        };
        for (fish, meals) in pond.fish.iter_mut().zip(pond.garden.growth.meals) {
            fish.restore(meals);
        }
        pond
    }
    pub fn idle(&self) -> bool {
        self.wind.is_idle()
            && self.touch < 0.025
            && !self.flock.active()
            && self.fish.iter().all(|f| f.food.is_none() && f.bite == 0.0)
    }
    pub fn ripples(&self) -> [[f32; 4]; 8] {
        self.wind.packed_impulses()
    }

    pub fn lily(&self, aspect: f32) -> [f32; 2] {
        [
            0.765 + (self.offset[0] * 0.023 + 0.004 * (self.time * 0.57).sin()) / aspect,
            0.889 + self.offset[1] * 0.014 + 0.003 * (self.time * 1.5).sin() + self.touch * 0.01,
        ]
    }

    pub fn tree(&self, side: usize, aspect: f32) -> tree::Tree {
        tree::Tree::pose(
            side,
            aspect,
            self.time,
            self.breeze,
            self.tree_bend[side][0],
        )
    }

    pub fn branch(&self, i: usize, _aspect: f32) -> (f32, f32, f32, f32) {
        let (x, y, h) = BRANCHES[i];
        // 垂枝的根部永远留在画面外。风先经过近岸再传至另一侧。
        let a = self.springs[i][0];
        let base = 0.18 * (i as f32 * 2.41).sin();
        (x, y, h, base + a)
    }

    pub fn release(&mut self) {
        self.flock.release();
    }

    // 最多五份有效鱼食，每条鱼只追一份。固定槽位避免连续点击时分配粒子或堆积事件。
    fn feed(&mut self, x: f32, y: f32, aspect: f32) {
        let mut order = [0usize, 1, 2, 3, 4];
        order.sort_unstable_by_key(|&i| {
            let f = &self.fish[i];
            let distance = ((f.pos[0] - x) * aspect).hypot((f.pos[1] - y) * 1.72);
            ((distance + f.belly * 0.32) * 10000.0) as i32
        });
        let mut offsets = [(0.0, 0.0), (-0.076, 0.032), (0.084, -0.028)].into_iter();
        for i in order {
            let fish = &mut self.fish[i];
            if fish.food.is_some() || fish.bite > 0.0 {
                continue;
            }
            let Some((dx, dy)) = offsets.next() else {
                break;
            };
            fish.food = Some([
                (x + dx / aspect).clamp(0.024, 0.976),
                (y + dy).clamp(0.614, 0.976),
            ]);
            fish.food_age = 0.0;
            fish.burst = 0.0;
        }
    }

    pub fn point(&mut self, x: f32, y: f32, aspect: f32, click: bool) {
        let dx = (x - self.cursor[0]) * aspect;
        let dy = y - self.cursor[1];
        if !click && dx * dx + dy * dy < 0.000001 {
            return;
        }
        self.cursor = [x, y];
        // 先处理遮挡水面的对象，只有落在空水域的轨迹才会激起水波。
        if self.flock.point(x, y, aspect, click) {
            self.wind.set_cursor(x, y, false);
            return;
        }
        if y < BANK {
            self.wind.set_cursor(x, y, false);
            let side = usize::from(x > 0.5);
            let shape = self.tree(side, aspect);
            let near_branch = (0..tree::COUNT).any(|i| {
                let [ax, ay, bx, by] = shape.segment(i);
                let (u, v) = ((bx - ax) * aspect, by - ay);
                let (px, py) = ((x - ax) * aspect, y - ay);
                let t = ((px * u + py * v) / (u * u + v * v)).clamp(0.0, 1.0);
                (px - u * t).hypot(py - v * t) < 0.053
            });
            if near_branch {
                let vel = &mut self.tree_bend[side][1];
                *vel = (*vel
                    + if click {
                        if side == 0 {
                            3.2
                        } else {
                            -3.2
                        }
                    } else {
                        dx * 4.0
                    })
                .clamp(-1.2, 1.2);
            }
            for i in (0..BRANCHES.len()).rev() {
                let (bx, by, h, a) = self.branch(i, aspect);
                let u = (x - bx) * aspect;
                let v = y - by;
                let along = v * a.cos() - u * a.sin();
                let across = u * a.cos() + v * a.sin();
                if along > 0.0 && along < h && across.abs() < h * 0.27 {
                    let kick = if click {
                        if across < 0.0 {
                            -1.23
                        } else {
                            1.23
                        }
                    } else {
                        dx * 6.2 + dy * 1.6
                    };
                    let spring = &mut self.springs[i];
                    spring[1] = (spring[1] + kick).clamp(-1.38, 1.38);
                    if click || (kick.abs() > 0.15 && self.time - self.scatter[2] > 1.3) {
                        self.scatter = [x, y, self.time, 1.0];
                    }
                    break;
                }
            }
            return;
        }
        let [lx, ly] = self.lily(aspect);
        let leaf = ((x - lx) * aspect / 0.111).powi(2) + ((y - ly) / 0.051).powi(2) < 1.0;
        let blossom = self.garden.growth.stage > 0
            && ((x - lx) * aspect / 0.075).powi(2) + ((y - ly + 0.043) / 0.046).powi(2) < 1.0;
        if leaf || blossom {
            self.wind.set_cursor(x, y, false);
            if !click {
                return;
            }
            self.touch = 1.0;
            self.garden.care();
            return;
        }
        self.wind.set_cursor(x, y, !click);
        if click {
            self.wind.trigger_ripple(x, y);
            self.feed(x, y, aspect);
        } else {
            for fish in &mut self.fish {
                fish.startle([x, y], aspect, 0.42);
            }
        }
    }

    pub fn update(&mut self, dt: f32, aspect: f32, cfg: &Config) {
        let dt = dt.clamp(0.0, 0.15);
        self.breeze = self.wind.update(dt, cfg.wind_strength);
        self.offset = self.wind.parallax_offset(cfg.parallax_strength);
        // 低帧率下仍按小步积分，避免关节弹簧在省电档发散。
        let steps = (dt * 90.0).ceil().max(1.0) as u32;
        let step = dt / steps as f32;
        for _ in 0..steps {
            self.elapsed += f64::from(step);
            self.time = self.elapsed as f32;
            for [angle, vel] in &mut self.tree_bend {
                *vel -= step * (*angle * 13.0 + *vel * 3.4);
                *angle += *vel * step;
            }
            for (i, [angle, vel]) in self.springs.iter_mut().enumerate() {
                let (x, _, h) = BRANCHES[i];
                let gust = wind::canopy(self.time, x, i) * self.breeze;
                let target = -0.105 * gust + self.offset[0] * h * 0.055;
                *vel += step * ((target - *angle) * (28.0 + 8.0 / h) - *vel * 8.8);
                *angle = (*angle + *vel * step).clamp(-0.20, 0.20);
            }
            for (i, fish) in self.fish.iter_mut().enumerate() {
                if fish.forage(step, aspect, self.garden.growth.meals[i]) {
                    self.garden.fed(i);
                    self.wind.trigger_ripple(fish.pos[0], fish.pos[1]);
                } else if fish.food.is_none() {
                    fish.swim(step, self.time, aspect);
                }
            }
            if let Some([x, y]) = self.flock.step(step, aspect) {
                self.wind.trigger_ripple(x, y);
            }
        }
        self.touch *= (-dt * 2.6).exp();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lily_is_independent_of_ripples_and_demo_clock() {
        let mut pond = Pond::default();
        let [x, y] = pond.lily(1.6);
        pond.point(x, y, 1.6, true);
        assert_eq!(pond.garden.growth.stage, 1);
        pond.point(x, y, 1.6, true);
        assert_eq!(pond.garden.growth.stage, 1);
        assert!(pond.ripples().iter().all(|r| r[2] == 0.0));
        pond.point(0.5, 0.83, 1.6, true);
        assert!(pond.ripples().iter().any(|r| r[2] > 0.0));
    }
    #[test]
    fn startled_fish_and_birds_return_to_idle() {
        let mut pond = Pond::default();
        let [x, y] = pond.fish[0].pos;
        pond.point(x, y, 1.78, false);
        assert!(pond.fish[0].burst > 0.4);
        assert_eq!(pond.fish[4].burst, 0.0);
        let [bx, by] = pond.flock.birds[0].pos;
        pond.point(bx, by - 0.04, 1.78, false);
        assert!(pond.flock.birds[0].alarm > 0.9);
        for _ in 0..40 {
            pond.update(0.125, 1.78, &Config::default());
        }
        assert!(pond.idle());
        assert!(pond.fish[0].burst < 0.01);
    }

    #[test]
    fn food_requires_a_bite_and_only_changes_the_eater() {
        for (x, y) in [(0.56, 0.81), (0.009, 0.952), (0.98, 0.61), (0.5, 0.78)] {
            let mut p = Pond::default();
            let initial = p.fish.each_ref().map(|f| f.length);
            p.point(x, y, 1.78, true);
            assert_eq!(p.garden.growth.meals, [0; 5]);
            assert_eq!(p.fish.iter().filter(|f| f.food.is_some()).count(), 3);
            for _ in 0..120 {
                p.update(0.1, 1.78, &Config::default());
            }
            assert_eq!(p.garden.growth.meals.iter().sum::<u8>(), 3, "{x},{y}");
            for (i, f) in p.fish.iter().enumerate() {
                assert!(f.food.is_none());
                assert_eq!(f.length > initial[i], p.garden.growth.meals[i] > 0);
                assert_eq!(f.belly > 0.0, p.garden.growth.meals[i] > 0);
            }
        }
    }

    #[test]
    fn growth_is_bounded_and_old_saves_are_compatible() {
        let legacy: garden::Growth = toml::from_str("stage=1\nlast_day=22").unwrap();
        assert_eq!(legacy.meals, [0; 5]);
        let mut pond = Pond::default();
        for _ in 0..25 {
            pond.garden.fed(2);
        }
        assert_eq!(pond.garden.growth.meals[2], 8);
        let f = &mut pond.fish[2];
        let start = f.length;
        f.restore(8);
        assert!((f.length / start - 1.31).abs() < 0.001);
        assert_eq!(f.belly, 0.0);
    }

    #[test]
    fn brush_rebounds_and_ambient_motion_sleeps() {
        let mut p = Pond::default();
        p.point(0.04, 0.13, 1.78, true);
        assert!(p.springs.iter().any(|s| s[1] != 0.0));
        for _ in 0..80 {
            p.update(0.125, 1.78, &Config::default());
        }
        assert!(p.idle());
        assert!(p.springs.iter().all(|s| s[0].abs() < 0.095));
    }
}
