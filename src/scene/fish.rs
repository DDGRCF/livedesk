#![forbid(unsafe_code)]

//! 鱼在池底平面上转向。速度、摆尾频率随避让动作一起变化。
use std::f32::consts::TAU;

pub struct Fish {
    pub pos: [f32; 2],
    pub heading: f32,
    pub phase: f32,
    pub length: f32,
    pub burst: f32,
    pub belly: f32,
    pub growth: f32,
    pub food: Option<[f32; 2]>,
    pub bite: f32,
    pub food_age: f32,
    base_length: f32,
    speed: f32,
    seed: f32,
    escape: f32,
}

impl Fish {
    fn new(x: f32, y: f32, heading: f32, length: f32, seed: f32) -> Self {
        Self {
            pos: [x, y],
            heading,
            phase: seed,
            length,
            seed,
            speed: 0.046 + 0.012 * seed.cos(),
            burst: 0.0,
            belly: 0.0,
            growth: 0.0,
            food: None,
            bite: 0.0,
            food_age: 0.0,
            base_length: length,
            escape: heading,
        }
    }

    pub fn school() -> [Self; 5] {
        [
            Self::new(0.56, 0.81, -0.38, 0.174, 0.1),
            Self::new(0.68, 0.72, 2.65, 0.121, 2.3),
            Self::new(0.45, 0.89, -0.65, 0.115, 4.8),
            Self::new(0.89, 0.77, 2.96, 0.144, 5.3),
            Self::new(0.24, 0.85, 0.42, 0.10, 3.1),
        ]
    }

    pub fn startle(&mut self, point: [f32; 2], aspect: f32, strength: f32) {
        if self.food.is_some() {
            return;
        }
        let dx = (self.pos[0] - point[0]) * aspect;
        let dy = (self.pos[1] - point[1]) * 2.0;
        let impulse = strength * (1.0 - dx.hypot(dy) / 0.32).max(0.0);
        if impulse > self.burst {
            self.escape = dy.atan2(dx);
            self.burst = impulse;
        }
    }

    pub fn restore(&mut self, meals: u8) {
        self.growth = meals.min(8) as f32 / 8.0;
        self.length = self.base_length * (1.0 + self.growth * 0.31);
    }

    // 只在鱼嘴到达食物时结算一次，饱腹随时间消退，体长和鳍形保留。
    pub fn forage(&mut self, dt: f32, aspect: f32, meals: u8) -> bool {
        self.belly = (self.belly - dt * 0.017).max(0.0);
        self.bite = (self.bite - dt * 2.8).max(0.0);
        let goal = meals.min(8) as f32 / 8.0;
        self.growth += (goal - self.growth) * (1.0 - (-dt * 1.25).exp());
        self.length = self.base_length * (1.0 + self.growth * 0.31);
        let Some([x, y]) = self.food else {
            return false;
        };
        self.food_age += dt;
        if self.food_age > 14.0 {
            self.food = None;
            return false;
        }
        let dx = (x - self.pos[0]) * aspect;
        let dy = (y - self.pos[1]) / 0.58;
        let (s, c) = self.heading.sin_cos();
        let distance = dx.hypot(dy);
        let mouth = 0.36 * self.length;
        if (dx - mouth * c).hypot(dy - mouth * s) < 0.024 {
            self.food = None;
            self.bite = 1.0;
            self.belly = (self.belly + 0.66).min(1.0);
            self.burst = 0.0;
            return true;
        }
        // 目标落在身下时先退让半个身位，再朝食物划水。
        let delta = (dy * c - dx * s).atan2(dx * c + dy * s);
        self.heading += delta.clamp(-dt * 4.6, dt * 4.6);
        let speed = if distance < mouth - 0.015 {
            -0.076
        } else {
            (distance * 1.3).min(0.27) * delta.cos().max(0.0)
        };
        self.pos[0] = (self.pos[0] + dt * speed * self.heading.cos() / aspect).clamp(0.009, 0.991);
        self.pos[1] = (self.pos[1] + dt * speed * self.heading.sin() * 0.58).clamp(0.604, 0.991);
        self.phase = (self.phase + dt * (5.0 + speed.abs() * 32.0)).rem_euclid(TAU * 10.0);
        false
    }

    pub fn swim(&mut self, dt: f32, t: f32, aspect: f32) {
        let [x, y] = self.pos;
        let (s, c) = self.heading.sin_cos();
        // 向前预判边界，转弯时保留惯性，不在岸边瞬间镜像翻转。
        let ahead = [x + c * 0.105 / aspect, y + s * 0.055];
        let inward = |v: f32, lo: f32, hi: f32| ((lo - v).max(0.0) - (v - hi).max(0.0)) * 32.0;
        let steer = 0.68 * (t * 0.89 + self.seed).sin() + 0.43 * (t * 0.37 - self.seed).cos();
        let (sy, sx) = (self.heading + steer).sin_cos();
        let (ey, ex) = self.escape.sin_cos();
        let dx = sx + 3.0 * self.burst * ex + inward(ahead[0], 0.12, 0.88);
        let dy = sy + 3.0 * self.burst * ey + inward(ahead[1], 0.70, 0.93) * 2.0;
        let turn = (dy * c - dx * s).atan2(dx * c + dy * s);
        let limit = dt * (1.7 + 4.8 * self.burst);
        // 以秒为单位平滑转向，避免高帧率时把每帧的偏角重复累加。
        self.heading += (turn * dt * (1.35 + self.burst * 3.0)).clamp(-limit, limit);
        let speed = self.speed * (1.0 + 0.28 * (self.phase * 0.20).sin() + 3.5 * self.burst);
        self.phase = (self.phase + dt * (2.2 + speed * 66.0)).rem_euclid(TAU * 10.0);
        self.pos[0] = (x + dt * speed * self.heading.cos() / aspect).clamp(0.009, 0.991);
        self.pos[1] = (y + dt * speed * self.heading.sin() * 0.52).clamp(0.604, 0.991);
        self.burst *= (-dt * 2.1).exp();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fish_turn_and_stay_in_the_pond() {
        for aspect in [0.65, 1.6, 2.33] {
            for mut fish in Fish::school() {
                let initial = fish.pos;
                fish.startle(initial, aspect, 1.0);
                for step in 0..3600 {
                    let heading = fish.heading;
                    fish.swim(0.1, step as f32 * 0.1, aspect);
                    assert!((fish.heading - heading).abs() < 0.66);
                    assert!((0.604..=0.991).contains(&fish.pos[1]));
                    assert!((0.0..1.0).contains(&fish.pos[0]));
                }
                assert_ne!(initial, fish.pos);
                assert!(fish.burst < 0.001);
            }
        }
    }
}
