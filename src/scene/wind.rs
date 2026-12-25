//! Lightweight wind field, damped parallax cursor, and zero-allocation impulse ring buffer.
//! Keeps CPU overhead near zero: max 8 impulses passed directly inside the scene uniform buffer.

pub const MAX_IMPULSES: usize = 8;

#[derive(Debug, Clone, Copy, Default)]
pub struct Impulse {
    /// Cursor UV (0..1) where the breeze/brush occurred.
    pub pos: [f32; 2],
    /// Strength (decays exponentially over ~2 seconds).
    pub strength: f32,
    /// Expanding wave radius in UV units.
    pub radius: f32,
}

pub struct WindState {
    target_cursor: [f32; 2],
    smooth_cursor: [f32; 2],
    cursor_vel: [f32; 2],
    last_raw_cursor: [f32; 2],
    idle_secs: f32,
    gust_phase: f32,
    impulse_cursor: usize,
    impulses: [Impulse; MAX_IMPULSES],
    trail_cooldown: f32,
}

impl Default for WindState {
    fn default() -> Self {
        Self::new()
    }
}

impl WindState {
    pub fn new() -> Self {
        Self {
            target_cursor: [0.5, 0.5],
            smooth_cursor: [0.5, 0.5],
            cursor_vel: [0.0, 0.0],
            last_raw_cursor: [0.5, 0.5],
            idle_secs: 10.0,
            gust_phase: 0.0,
            impulse_cursor: 0,
            impulses: [Impulse::default(); MAX_IMPULSES],
            trail_cooldown: 0.0,
        }
    }

    /// Feed normalized cursor coordinates (0..1). Skips impulse generation when cursor hasn't moved.
    pub fn set_cursor(&mut self, x: f32, y: f32) {
        let nx = x.clamp(0.0, 1.0);
        let ny = y.clamp(0.0, 1.0);
        let dx = nx - self.last_raw_cursor[0];
        let dy = ny - self.last_raw_cursor[1];
        let dist2 = dx * dx + dy * dy;

        if dist2 > 1e-6 {
            self.last_raw_cursor = [nx, ny];
            self.target_cursor = [nx, ny];
            self.idle_secs = 0.0;

            if self.trail_cooldown <= 0.0 && dist2 > 0.00025 {
                let speed = dist2.sqrt().min(0.18);
                let strength = (speed * 7.5).clamp(0.22, 0.78);
                self.push_impulse([nx, ny], strength, 0.055);
                self.trail_cooldown = 0.09;
            }
        }
    }

    /// Gentle breeze ripple when the user clicks on empty desktop / preview canvas.
    pub fn trigger_ripple(&mut self, x: f32, y: f32) {
        self.idle_secs = 0.0;
        self.push_impulse([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)], 1.0, 0.04);
    }

    fn push_impulse(&mut self, pos: [f32; 2], strength: f32, radius: f32) {
        self.impulses[self.impulse_cursor] = Impulse {
            pos,
            strength,
            radius,
        };
        self.impulse_cursor = (self.impulse_cursor + 1) % MAX_IMPULSES;
    }

    pub fn update(&mut self, dt: f32, wind_multiplier: f32) -> f32 {
        let dt = dt.clamp(0.0, 0.1);
        self.idle_secs = (self.idle_secs + dt).min(60.0);
        self.trail_cooldown = (self.trail_cooldown - dt).max(0.0);

        // Smooth damped spring-like parallax interpolation.
        let follow = 1.0 - (-dt * 4.5).exp();
        let prev_x = self.smooth_cursor[0];
        let prev_y = self.smooth_cursor[1];
        self.smooth_cursor[0] += (self.target_cursor[0] - self.smooth_cursor[0]) * follow;
        self.smooth_cursor[1] += (self.target_cursor[1] - self.smooth_cursor[1]) * follow;
        if dt > 1e-4 {
            self.cursor_vel[0] = (self.smooth_cursor[0] - prev_x) / dt;
            self.cursor_vel[1] = (self.smooth_cursor[1] - prev_y) / dt;
        }

        // Decay & expand impulses in place (no allocation).
        for imp in &mut self.impulses {
            if imp.strength > 0.002 {
                imp.strength *= (-dt * 1.65).exp();
                imp.radius += dt * 0.22;
            } else {
                imp.strength = 0.0;
            }
        }

        // Organic gentle double-frequency breeze + occasional soft swell ("微风拂过").
        self.gust_phase += dt * 0.22;
        let slow_gust = (self.gust_phase * 0.50).sin().max(0.0);
        let gust_swell = slow_gust * slow_gust * 0.34;
        let base_breeze = 0.18 + 0.08 * (self.gust_phase * 1.15).sin();
        (base_breeze + gust_swell) * wind_multiplier
    }

    pub fn parallax_offset(&self, strength: f32) -> [f32; 2] {
        [
            (self.smooth_cursor[0] - 0.5) * strength,
            (self.smooth_cursor[1] - 0.5) * strength,
        ]
    }

    pub fn is_idle(&self) -> bool {
        self.idle_secs > 1.8 && !self.has_active_impulse()
    }

    pub fn has_active_impulse(&self) -> bool {
        self.impulses.iter().any(|imp| imp.strength > 0.04)
    }

    pub fn packed_impulses(&self) -> [[f32; 4]; MAX_IMPULSES] {
        let mut out = [[0.0f32; 4]; MAX_IMPULSES];
        for (dst, src) in out.iter_mut().zip(self.impulses.iter()) {
            *dst = [src.pos[0], src.pos[1], src.strength, src.radius];
        }
        out
    }
}
