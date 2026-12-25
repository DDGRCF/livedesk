#![forbid(unsafe_code)]
//! Independent distant & midground interactive entities rendered BEHIND the foreground
//! roses and hanging ivy vines (true 2.5D depth occlusion!):
//!   - Flapping woodland bird flocks startled from distant pine forests or the chateau
//!   - Fluttering meadow butterflies lifting off when clicking/brushing the open hillside
//!   - Floating golden castle lantern wisps rising from the chateau at dusk & night
//!   - Ethereal rising mist wisps stirred from the valley gorge & shadowed trees
//!   - Interactive cloud sunbeam breakthroughs (daytime sky click) & lunar halo ripples (night moon click)

use bytemuck::{Pod, Zeroable};

pub const MAX_DISTANT_ACTORS: usize = 48;
pub const CHATEAU_POS: [f32; 2] = [0.635, 0.475];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DistantActorKind {
    Bird = 0,
    Butterfly = 1,
    CastleLantern = 2,
    MistWisp = 3,
}

#[derive(Debug, Clone, Copy)]
struct Actor {
    kind: DistantActorKind,
    pos: [f32; 2],
    vel: [f32; 2],
    age: f32,
    life: f32,
    size: f32,
    phase: f32,
    seed: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct DistantActorInstance {
    /// xy = world UV (with subtle distant parallax), z = size, w = heading/tilt rad
    pub pos_size_rot: [f32; 4],
    /// x = kind (0=bird, 1=butterfly, 2=lantern, 3=mist), y = flap/pulse phase, z = alpha, w = seed
    pub state: [f32; 4],
}

pub struct DistantWorld {
    actors: Vec<Actor>,
    rng_state: u32,
    hover_cooldown: f32,
    ambient_bird_timer: f32,

    /// Daytime cloud parting sunbeam breakthrough: xy=origin, z=strength(0..1), w=is_lunar_ripple(0/1)
    pub sky_event: [f32; 4],
}

impl Default for DistantWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl DistantWorld {
    pub fn new() -> Self {
        Self {
            actors: Vec::with_capacity(MAX_DISTANT_ACTORS),
            rng_state: 0x5EED_CAFE,
            hover_cooldown: 0.0,
            ambient_bird_timer: 6.5,
            sky_event: [0.5, 0.2, 0.0, 0.0],
        }
    }

    fn next_f32(&mut self) -> f32 {
        // Tiny xorshift32 (zero deps, deterministic in tests)
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32) / (u32::MAX as f32)
    }

    fn push_actor(&mut self, actor: Actor) {
        if self.actors.len() >= MAX_DISTANT_ACTORS {
            // Recycle oldest actor so allocation never grows
            self.actors.remove(0);
        }
        self.actors.push(actor);
    }

    /// Gentle hover disturbance in distant zones (forest mist wisps, meadow butterflies, castle wisps).
    pub fn on_hover(&mut self, cx: f32, cy: f32, night_factor: f32) {
        if self.hover_cooldown > 0.0 {
            return;
        }
        let cdx = cx - CHATEAU_POS[0];
        let cdy = cy - CHATEAU_POS[1];
        if cdx * cdx + cdy * cdy < 0.0085 && night_factor > 0.35 {
            self.spawn_castle_lanterns(CHATEAU_POS[0], CHATEAU_POS[1], 1);
            self.hover_cooldown = 0.65;
        } else if (0.58..0.88).contains(&cy) && (0.22..0.78).contains(&cx) && night_factor < 0.55 {
            self.spawn_butterflies(cx, cy, 1);
            self.hover_cooldown = 0.85;
        } else if (0.38..0.60).contains(&cy) && (0.14..0.86).contains(&cx) {
            self.spawn_mist_wisps(cx, cy, 1);
            self.hover_cooldown = 0.45;
        }
    }

    /// Context-rich click response in EVERY distant & midground zone!
    pub fn on_click(&mut self, cx: f32, cy: f32, night_factor: f32, moon_pos: [f32; 2]) {
        let cdx = cx - CHATEAU_POS[0];
        let cdy = cy - CHATEAU_POS[1];

        // 1. Distant Baroque Chateau click:
        //    Daytime -> flock of doves rises from towers; Dusk/Night -> floating golden fairy lanterns!
        if cdx * cdx + cdy * cdy < 0.0095 {
            if night_factor < 0.55 {
                self.spawn_bird_flock(CHATEAU_POS[0], CHATEAU_POS[1] - 0.015, 6);
            } else {
                self.spawn_castle_lanterns(CHATEAU_POS[0], CHATEAU_POS[1] - 0.01, 5);
            }
            self.spawn_mist_wisps(CHATEAU_POS[0], CHATEAU_POS[1] + 0.02, 3);
            return;
        }

        // 2. Upper Sky / Clouds / Moon click:
        //    Night near moon -> silvery lunar halo ripple across clouds;
        //    Daytime clouds -> part clouds & pour golden sunbeam shaft into valley!
        if cy < 0.34 {
            let mdx = cx - moon_pos[0];
            let mdy = cy - moon_pos[1];
            if night_factor >= 0.45 && (mdx * mdx + mdy * mdy) < 0.012 {
                self.sky_event = [moon_pos[0], moon_pos[1], 1.0, 1.0];
            } else if night_factor < 0.55 {
                self.sky_event = [cx.clamp(0.12, 0.88), cy.clamp(0.06, 0.28), 1.0, 0.0];
                // A couple of distant birds gliding through the sunlit sky
                self.spawn_bird_flock(cx, (cy + 0.08).min(0.42), 3);
            }
            return;
        }

        // 3. Distant pine forests & misty mountain slopes (y: 0.34..0.63):
        //    Day/dusk -> startles a graceful flock of silhouetted woodland birds from the trees!
        //    Night -> awakens glowing valley mist curls & distant spirit lights!
        if cy < 0.63 {
            if night_factor < 0.65 {
                self.spawn_bird_flock(cx, cy, 7);
            } else {
                self.spawn_castle_lanterns(cx, cy, 4);
            }
            self.spawn_mist_wisps(cx, cy, 4);
            return;
        }

        // 4. Open sunlit midground meadow (y >= 0.63):
        //    Day/dusk -> fluttering meadow butterflies lift off from the grass;
        //    Night -> soft golden wisps float up from the meadow!
        if night_factor < 0.60 {
            self.spawn_butterflies(cx, cy, 4);
        } else {
            self.spawn_castle_lanterns(cx, cy, 3);
        }
    }

    pub fn spawn_bird_flock(&mut self, ox: f32, oy: f32, count: usize) {
        let dir_x = if ox > 0.55 { -1.0 } else { 1.0 };
        for i in 0..count {
            let r1 = self.next_f32();
            let r2 = self.next_f32();
            let r3 = self.next_f32();
            let spread_x = (r1 - 0.5) * 0.055;
            let spread_y = (r2 - 0.5) * 0.032;
            let speed_x = dir_x * (0.048 + r3 * 0.042);
            let speed_y = -(0.022 + r2 * 0.024);
            self.push_actor(Actor {
                kind: DistantActorKind::Bird,
                pos: [ox + spread_x, oy + spread_y],
                vel: [speed_x, speed_y],
                age: 0.0,
                life: 4.5 + r1 * 2.4,
                size: 0.011 + r3 * 0.008, // crisp distant scale!
                phase: i as f32 * 1.1 + r2 * 6.28,
                seed: r1,
            });
        }
    }

    pub fn spawn_butterflies(&mut self, ox: f32, oy: f32, count: usize) {
        for i in 0..count {
            let r1 = self.next_f32();
            let r2 = self.next_f32();
            let r3 = self.next_f32();
            self.push_actor(Actor {
                kind: DistantActorKind::Butterfly,
                pos: [ox + (r1 - 0.5) * 0.05, oy + (r2 - 0.5) * 0.04],
                vel: [(r1 - 0.5) * 0.06, -(0.028 + r3 * 0.026)],
                age: 0.0,
                life: 4.2 + r2 * 2.2,
                size: 0.014 + r3 * 0.009,
                phase: i as f32 * 1.7 + r1 * 6.28,
                seed: r3,
            });
        }
    }

    pub fn spawn_castle_lanterns(&mut self, ox: f32, oy: f32, count: usize) {
        for i in 0..count {
            let r1 = self.next_f32();
            let r2 = self.next_f32();
            let r3 = self.next_f32();
            self.push_actor(Actor {
                kind: DistantActorKind::CastleLantern,
                pos: [ox + (r1 - 0.5) * 0.035, oy + (r2 - 0.5) * 0.02],
                vel: [(r1 - 0.5) * 0.014, -(0.014 + r3 * 0.014)],
                age: 0.0,
                life: 5.5 + r2 * 2.8,
                size: 0.013 + r3 * 0.011,
                phase: i as f32 * 2.0 + r1 * 6.28,
                seed: r2,
            });
        }
    }

    pub fn spawn_mist_wisps(&mut self, ox: f32, oy: f32, count: usize) {
        for i in 0..count {
            let r1 = self.next_f32();
            let r2 = self.next_f32();
            self.push_actor(Actor {
                kind: DistantActorKind::MistWisp,
                pos: [ox + (r1 - 0.5) * 0.05, oy + (r2 - 0.5) * 0.025],
                vel: [0.012 + (r1 - 0.35) * 0.018, -(0.005 + r2 * 0.008)],
                age: 0.0,
                life: 3.0 + r1 * 1.5,
                size: 0.034 + r2 * 0.028,
                phase: i as f32 + r2 * 6.28,
                seed: r1,
            });
        }
    }

    pub fn update(&mut self, dt: f32, wind_val: f32, night_factor: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.hover_cooldown = (self.hover_cooldown - dt).max(0.0);

        // Smooth decay for interactive sky sunbeam breakthrough / lunar halo ripple
        if self.sky_event[2] > 0.002 {
            self.sky_event[2] *= (-dt * 0.52).exp();
        } else {
            self.sky_event[2] = 0.0;
        }

        // Occasional subtle ambient flock gliding across the distant valley in daytime
        if night_factor < 0.45 {
            self.ambient_bird_timer -= dt;
            if self.ambient_bird_timer <= 0.0 && self.actors.len() < 12 {
                let side_x = if self.next_f32() > 0.5 { 0.16 } else { 0.80 };
                let y = 0.36 + self.next_f32() * 0.12;
                self.spawn_bird_flock(side_x, y, 4);
                self.ambient_bird_timer = 14.0 + self.next_f32() * 10.0;
            }
        }

        for a in &mut self.actors {
            a.age += dt;
            match a.kind {
                DistantActorKind::Bird => {
                    // Graceful soaring arc with gentle wind drift & subtle lift
                    let flap_speed = 9.5 + a.seed * 3.5;
                    a.phase += dt * flap_speed;
                    a.vel[0] += wind_val * 0.004 * dt;
                    a.vel[1] += ((a.age * 1.6 + a.seed * 6.0).sin() * 0.008 - 0.002) * dt;
                    a.pos[0] += a.vel[0] * dt;
                    a.pos[1] += a.vel[1] * dt;
                }
                DistantActorKind::Butterfly => {
                    // Erratic delicate flutter upward & sideways
                    a.phase += dt * (15.0 + a.seed * 5.0);
                    let flutter_x = (a.age * 4.2 + a.seed * 12.0).sin() * 0.025;
                    let flutter_y = (a.age * 5.6 + a.seed * 9.0).cos() * 0.018;
                    a.pos[0] += (a.vel[0] + flutter_x + wind_val * 0.012) * dt;
                    a.pos[1] += (a.vel[1] + flutter_y) * dt;
                }
                DistantActorKind::CastleLantern => {
                    // Dreamy floating rise swaying softly in the breeze
                    a.phase += dt * (2.2 + a.seed * 1.5);
                    let drift = (a.age * 1.3 + a.seed * 10.0).sin() * 0.012 + wind_val * 0.006;
                    a.pos[0] += (a.vel[0] + drift) * dt;
                    a.pos[1] += a.vel[1] * dt;
                }
                DistantActorKind::MistWisp => {
                    a.phase += dt * 1.2;
                    a.pos[0] += (a.vel[0] + wind_val * 0.014) * dt;
                    a.pos[1] += a.vel[1] * dt;
                    a.size += dt * 0.018;
                }
            }
        }

        self.actors.retain(|a| {
            a.age < a.life && a.pos[0] > -0.15 && a.pos[0] < 1.15 && a.pos[1] > -0.15 && a.pos[1] < 1.15
        });
    }

    pub fn is_active(&self) -> bool {
        !self.actors.is_empty() || self.sky_event[2] > 0.02
    }

    pub fn build_instances(&self, parallax: [f32; 2]) -> Vec<DistantActorInstance> {
        let mut out = Vec::with_capacity(self.actors.len());
        for a in &self.actors {
            let p_scale = match a.kind {
                DistantActorKind::Bird => 0.045,
                DistantActorKind::CastleLantern => 0.032,
                DistantActorKind::MistWisp => 0.055,
                DistantActorKind::Butterfly => 0.12,
            };
            let fade_in = (a.age / 0.45).clamp(0.0, 1.0);
            let fade_out = ((a.life - a.age) / 1.1).clamp(0.0, 1.0);
            let alpha = fade_in * fade_out;
            // Subtle perspective shrink as birds fly further into the sky/horizon
            let shrink = if matches!(a.kind, DistantActorKind::Bird) {
                1.0 - (a.age / a.life) * 0.35
            } else {
                1.0
            };
            let heading = a.vel[1].atan2(a.vel[0].abs().max(0.01)) * 0.45
                * if a.vel[0] < 0.0 { -1.0 } else { 1.0 };

            out.push(DistantActorInstance {
                pos_size_rot: [
                    a.pos[0] + parallax[0] * p_scale,
                    a.pos[1] + parallax[1] * p_scale,
                    a.size * shrink,
                    heading,
                ],
                state: [a.kind as u32 as f32, a.phase, alpha, a.seed],
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_distant_zone_clicks_spawn_actors() {
        let mut dw = DistantWorld::new();
        // Click distant forest in daytime -> spawns bird flock + mist wisps
        dw.on_click(0.30, 0.45, 0.0, [0.5, 0.2]);
        assert!(dw.actors.iter().any(|a| a.kind == DistantActorKind::Bird));

        // Click daytime clouds -> triggers sunbeam breakthrough
        dw.on_click(0.45, 0.16, 0.0, [0.5, 0.2]);
        assert!(dw.sky_event[2] > 0.9 && dw.sky_event[3] < 0.5);

        // Click distant chateau at night -> spawns rising golden lanterns
        dw.on_click(CHATEAU_POS[0], CHATEAU_POS[1], 1.0, [0.5, 0.2]);
        assert!(dw.actors.iter().any(|a| a.kind == DistantActorKind::CastleLantern));

        // Click open meadow in daytime -> spawns fluttering butterflies
        dw.on_click(0.50, 0.78, 0.0, [0.5, 0.2]);
        assert!(dw.actors.iter().any(|a| a.kind == DistantActorKind::Butterfly));
    }
}
