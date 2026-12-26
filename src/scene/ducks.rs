#![forbid(unsafe_code)]
//! 鸭群共享水域，每只鸭子独立选路、划水和觅食。位置保存在水面坐标中。
use std::f32::consts::{PI, TAU};

const HOLD: f32 = 0.68;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Swim,
    Takeoff,
    Away,
    Peek,
}

#[derive(Clone, Copy)]
pub struct Duck {
    pub pos: [f32; 2],
    pub size: f32,
    pub yaw: f32,
    pub stroke: f32,
    pub alarm: f32,
    pub altitude: f32,
    pub beat: f32,
    pub spread: f32,
    pub dip: f32,
    pub glance: f32,
    pub lead: f32,
    pub attention: f32,
    angular_speed: f32,
    pub speed: f32,
    mode: Mode,
    age: f32,
    next: f32,
    goal: [f32; 2],
    seed: u32,
    forage_in: f32,
    look_in: f32,
    turn: f32,
}

impl Duck {
    fn new(i: usize, seed: u32) -> Self {
        let pos = [[0.41, 0.695], [0.305, 0.67], [0.26, 0.718], [0.21, 0.661]][i];
        let mut d = Self {
            pos,
            size: if i == 0 { 0.191 } else { 0.073 },
            yaw: [0.0, -0.26, 0.78, -0.09][i],
            stroke: i as f32 * 1.83,
            mode: Mode::Swim,
            age: 0.0,
            next: 0.0,
            goal: pos,
            seed: seed.wrapping_add(9831221 * i as u32),
            alarm: 0.0,
            speed: 0.035,
            altitude: 0.0,
            beat: 0.0,
            spread: 0.0,
            dip: 0.0,
            glance: 0.0,
            lead: 0.0,
            attention: 0.0,
            angular_speed: 0.0,
            forage_in: 1.5 + i as f32 * 1.35,
            look_in: 0.0,
            turn: 0.0,
        };
        d.goal = [pos[0] + 0.13 + d.random() * 0.19, 0.634 + 0.12 * d.random()];
        d.next = 2.0 + 4.0 * d.random();
        d
    }

    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 16777216.0
    }

    pub fn visible(&self) -> bool {
        self.mode != Mode::Away
    }

    fn hits(&self, x: f32, y: f32, aspect: f32) -> bool {
        if !matches!(self.mode, Mode::Swim | Mode::Peek) {
            return false;
        }
        let u = (x - self.pos[0]) * aspect / self.size;
        let v = (self.pos[1] - y) / self.size;
        let head = (0.31 + 0.26 * self.dip) * self.yaw.cos();
        let neck = 0.424 - 0.29 * self.dip;
        (u / 0.46).powi(2) + ((v - 0.115) / 0.23).powi(2) < 1.0
            || (u - head).hypot(v - neck) < 0.233
    }

    fn scare(&mut self) {
        self.mode = Mode::Takeoff;
        self.age = 0.0;
        self.alarm = 1.0;
        self.goal[0] = if self.pos[0] < 0.3 {
            1.0
        } else if self.pos[0] > 0.7 {
            0.0
        } else {
            f32::from(self.yaw.cos() >= 0.0)
        };
    }

    fn steer(&mut self, angle: f32, dt: f32, rate: f32) {
        let delta = angle - self.yaw;
        let turn = delta.sin().atan2(delta.cos());
        // 先移动视线，再让躯干带着角速度跟上。跨越 ±π 时走短弧。
        self.lead += (turn.clamp(-0.62, 0.62) - self.lead) * (1.0 - (-10.0 * dt).exp());
        let desired = (turn * 4.0).clamp(-rate, rate);
        self.angular_speed += (desired - self.angular_speed) * (1.0 - (-7.5 * dt).exp());
        self.yaw += self.angular_speed * dt;
    }

    fn update(&mut self, dt: f32, aspect: f32, i: usize, others: &[Duck; 4], held: bool) {
        self.age += dt;
        self.attention += (self.alarm - self.attention) * (1.0 - (-8.5 * dt).exp());
        self.alarm *= (-dt * 1.72).exp();
        self.look_in -= dt;
        if self.look_in <= 0.0 {
            self.turn = (self.random() - 0.5) * 1.36;
            self.look_in = 0.58 + self.random() * 2.8;
        }
        self.glance += (self.turn - self.glance) * dt * 4.3;
        let adult = i == 0;
        match self.mode {
            Mode::Away => {
                if self.age >= self.next {
                    // 在视野外换边，探出头后短暂停住，再划进来。
                    let left = self.random() < 0.5;
                    self.yaw = if left { 0.0 } else { PI };
                    self.pos = [
                        if left {
                            -0.86 * self.size / aspect
                        } else {
                            1.0 + 0.86 * self.size / aspect
                        },
                        0.645 + 0.099 * self.random(),
                    ];
                    self.mode = Mode::Peek;
                    self.altitude = 0.0;
                    self.alarm = 0.0;
                    self.beat = 0.0;
                    self.lead = 0.0;
                    self.angular_speed = 0.0;
                    self.spread = 0.0;
                    self.speed = 0.0;
                    self.next = 1.8 + self.random() * 1.35;
                    self.age = 0.0;
                }
                return;
            }
            Mode::Peek => {
                let dir = self.yaw.cos();
                let beyond = if dir > 0.0 {
                    -self.pos[0]
                } else {
                    self.pos[0] - 1.0
                };
                let paused = beyond * aspect < 0.20 * self.size && self.age < self.next;
                self.speed = if paused {
                    0.0
                } else {
                    0.058 + 0.25 * self.size
                };
                self.pos[0] += dir * self.speed * dt / aspect;
                if beyond < -(0.73 * self.size / aspect).max(0.061) {
                    self.mode = Mode::Swim;
                    self.age = 0.0;
                    self.goal = [0.49, 0.68];
                    self.next = 2.1;
                }
            }
            Mode::Takeoff => {
                self.dip *= (-dt * 8.0).exp();
                let a = self.age;
                self.steer(if self.goal[0] > 0.5 { 0.30 } else { PI - 0.30 }, dt, 5.6);
                let flap = if adult { 3.1 } else { 3.85 };
                // 起飞前先在水面调转方向，避免拍翼中途换向。
                let aligned = self.yaw.cos() * (self.goal[0] * 2.0 - 1.0) > 0.36;
                if !aligned {
                    self.age = 0.0;
                    self.speed = 0.0;
                    return;
                }
                self.spread = (a / 0.31).min(1.0);
                self.beat = ((a - 0.28).max(0.0) * flap).fract();
                self.speed = (0.052 + 0.47 * a).min(0.69);
                self.altitude = (a - 0.4).max(0.0).powf(1.45) * 0.31;
                self.pos[0] += self.yaw.cos() * self.speed * dt / aspect;

                if self.altitude > 1.1
                    || self.pos[0] < -0.3 / aspect
                    || self.pos[0] > 1.0 + 0.3 / aspect
                {
                    self.mode = Mode::Away;
                    self.age = 0.0;
                    self.next = 5.5 + 6.0 * self.random();
                }
            }
            Mode::Swim => {
                self.forage_in -= dt;
                if self.forage_in < -1.28 {
                    self.forage_in = 2.0 + self.random() * 6.7;
                }
                let forage = (-self.forage_in / 1.28).clamp(0.0, 1.0);
                let dip = (PI * forage).sin().powi(2) * (1.0 - self.attention);
                self.dip += (dip - self.dip) * (1.0 - (-15.0 * dt).exp());
                let close = ((self.goal[0] - self.pos[0]) * aspect)
                    .hypot((self.goal[1] - self.pos[1]) * 2.7)
                    < 0.059;
                if self.age >= self.next || close {
                    let mother = others[0];
                    let center = if !adult && mother.mode == Mode::Swim && self.random() < 0.71 {
                        mother.pos[0] - mother.yaw.cos() * 0.17 / aspect
                    } else {
                        self.random()
                    };
                    self.goal = [
                        (center + (self.random() - 0.5) * 0.32).clamp(0.12, 0.88),
                        0.642 + self.random() * 0.139,
                    ];
                    self.age = 0.0;
                    self.next = 3.3 + self.random() * 6.7;
                }
                let mut dx = (self.goal[0] - self.pos[0]) * aspect;
                let mut dz = (self.goal[1] - self.pos[1]) * 3.5;
                for (j, other) in others.iter().enumerate() {
                    if i == j || other.mode != Mode::Swim {
                        continue;
                    }
                    let x = (self.pos[0] - other.pos[0]) * aspect;
                    let z = (self.pos[1] - other.pos[1]) * 2.3;
                    let gap = x.hypot(z).max(0.001);
                    let separation = ((self.size + other.size) * 0.74 - gap).max(0.0) * 6.0 / gap;
                    dx += x * separation;
                    dz += z * separation;
                }
                self.steer(dz.atan2(dx), dt, if adult { 1.13 } else { 1.67 });
                let stroke = 0.88 + 0.27 * self.stroke.sin();
                let pace = if adult { 0.055 } else { 0.063 };
                let target = if held {
                    0.0
                } else {
                    (pace + 0.085 * self.alarm) * stroke * (1.0 - self.dip * 0.92)
                };
                self.speed += (target - self.speed) * dt * 4.0;
                self.pos[0] =
                    (self.pos[0] + dt * self.speed * self.yaw.cos() / aspect).clamp(0.058, 0.942);
                self.pos[1] =
                    (self.pos[1] + dt * self.speed * self.yaw.sin() * 0.33).clamp(0.627, 0.794);
            }
        }
        self.stroke = (self.stroke
            + dt * (2.25 + self.speed * 46.0 + if adult { 0.0 } else { 1.6 }))
        .rem_euclid(TAU);
    }
}

pub struct Flock {
    pub birds: [Duck; 4],
    held: Option<(usize, [f32; 2], f32)>,
}

impl Flock {
    pub fn new(seed: u32) -> Self {
        Self {
            birds: std::array::from_fn(|i| Duck::new(i, seed)),
            held: None,
        }
    }

    pub fn release(&mut self) {
        self.held = None;
    }

    pub fn point(&mut self, x: f32, y: f32, aspect: f32, press: bool) -> bool {
        if press {
            self.release();
        }
        if let Some((_, p, _)) = self.held {
            if ((x - p[0]) * aspect).hypot(y - p[1]) < 0.035 {
                return true;
            }
            self.release();
        }
        if let Some((i, bird)) = self
            .birds
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| b.hits(x, y, aspect))
            .max_by(|a, b| a.1.pos[1].total_cmp(&b.1.pos[1]))
        {
            bird.alarm = 1.0;
            if press {
                self.held = Some((i, [x, y], 0.0));
            }
            return true;
        }
        false
    }

    pub fn active(&self) -> bool {
        self.held.is_some()
            || self
                .birds
                .iter()
                .any(|b| b.alarm > 0.025 || b.mode == Mode::Takeoff)
    }

    pub fn step(&mut self, dt: f32, aspect: f32) -> Option<[f32; 2]> {
        let mut splash = None;
        if let Some((i, _, elapsed)) = &mut self.held {
            *elapsed += dt;
            if *elapsed >= HOLD {
                self.birds[*i].scare();
                splash = Some(self.birds[*i].pos);
                self.held = None;
            }
        }
        let prev = self.birds;
        for (i, b) in self.birds.iter_mut().enumerate() {
            b.update(dt, aspect, i, &prev, self.held.is_some_and(|h| h.0 == i));
        }
        splash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_press_and_drag_cancel_takeoff() {
        let mut flock = Flock::new(12);
        for drag in [false, true] {
            let [x, y] = flock.birds[0].pos;
            assert!(flock.point(x, y - 0.02, 1.78, true));
            for _ in 0..24 {
                flock.step(0.01, 1.78);
            }
            if drag {
                flock.point(x + 0.18, y, 1.78, false);
            } else {
                flock.release();
            }
            for _ in 0..100 {
                flock.step(0.01, 1.78);
            }
            assert_eq!(flock.birds[0].mode, Mode::Swim);
        }
    }

    #[test]
    fn every_bird_can_fly_hide_and_return_without_teleporting() {
        for index in 0..4 {
            let mut flock = Flock::new(17);
            let [x, y] = flock.birds[index].pos;
            assert!(flock.point(x, y - 0.011, 1.78, true));
            let mut seen = [false; 3];
            for _ in 0..2240 {
                let old = flock.birds[index];
                flock.step(0.01, 1.78);
                let b = flock.birds[index];
                if old.visible() && b.visible() {
                    assert!((b.pos[0] - old.pos[0]).abs() < 0.01);
                }
                match b.mode {
                    Mode::Takeoff => seen[0] = true,
                    Mode::Away => seen[1] = true,
                    Mode::Peek => seen[2] = true,
                    _ => {}
                }
            }
            assert_eq!(seen, [true; 3]);
            assert_eq!(flock.birds[index].mode, Mode::Swim);
        }
    }
}
