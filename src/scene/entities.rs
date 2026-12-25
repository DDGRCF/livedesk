#![forbid(unsafe_code)]
//! Independent 2.5D botanical entity scene graph with per-entity damped spring physics.
//! Every flower cluster, peony, poppy clump, fern frond, and hanging ivy vine is a separate
//! object with its own anchor pivot, Z-depth occlusion, collision radius, wind phase, and
//! physical deflection — pushing one aside literally reveals the real meadow behind it!

use bytemuck::{Pod, Zeroable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SpriteKind {
    RoseCluster = 0,
    PeonyHydrangea = 1,
    PoppyBluebell = 2,
    FernFrond = 3,
    HangingVine = 4,
}

pub const SPRITE_COUNT: usize = 5;

#[derive(Debug, Clone)]
pub struct Entity {
    pub kind: SpriteKind,
    /// Anchor position in normalized screen UV (0..1, y=0 top, y=1 bottom).
    pub base_pos: [f32; 2],
    /// Drawn height as fraction of viewport height; width derives from sprite aspect.
    pub height_frac: f32,
    /// Pivot point in sprite UV (e.g. [0.5, 0.94] stem base, [0.5, 0.06] hanging root).
    pub anchor: [f32; 2],
    pub base_rot: f32,
    pub flip_x: bool,
    /// 0.0 (far midground edge) -> 1.0 (closest framing hero). Drives Z-order & parallax!
    pub depth: f32,
    /// World collision radius in UV (aspect-corrected roughly).
    pub hit_radius: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub wind_gain: f32,
    pub phase: f32,
    /// Subtle per-instance warmth tint variation (-0.08..+0.08).
    pub warmth: f32,

    // Live spring physics state (per independent entity!)
    pub angle: f32,
    pub ang_vel: f32,
    pub push: [f32; 2],
    pub push_vel: [f32; 2],
    /// Subtle dew/rim shimmer woken when pointer touches or clicks this specific entity.
    pub shimmer: f32,
}

impl Entity {
    /// Center of the interactive blossom/foliage mass in screen UV (for hit testing!).
    pub fn interactive_center(&self, aspect: f32) -> [f32; 2] {
        let h = self.height_frac;
        let w = h / aspect.max(0.5);
        let dir: f32 = if matches!(self.kind, SpriteKind::HangingVine) {
            1.0
        } else {
            -1.0
        };
        let cx = self.base_pos[0] + self.push[0] + self.angle.sin() * w * 0.48 * dir.abs();
        let cy = self.base_pos[1] + self.push[1] + dir * h * 0.48;
        [cx, cy]
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct EntityInstance {
    /// xy = anchor world UV (with parallax + spring push), zw = width_uv, height_uv
    pub pos_size: [f32; 4],
    /// xy = pivot UV inside sprite, z = final angle rad, w = flip_x (-1.0 or +1.0)
    pub anchor_rot_flip: [f32; 4],
    /// x = sprite index (0..4), y = depth (0..1), z = shimmer (0..1), w = warmth
    pub meta: [f32; 4],
}

pub struct EntityScene {
    pub entities: Vec<Entity>,
    /// Per-sprite natural aspect ratio (width / height), updated when textures load.
    pub sprite_aspects: [f32; SPRITE_COUNT],
    last_cursor: Option<[f32; 2]>,
    pub castle_glow: f32,
    pub castle_boost: f32,
    pub shooting_star_t: f32,
    pub shooting_star_origin: [f32; 2],
}

impl Default for EntityScene {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityScene {
    pub fn new() -> Self {
        let mut entities = vec![
            // === Layer 0: Low grounded meadow wildflowers extending softly toward center (never floating!) ===
            e(SpriteKind::PoppyBluebell, [0.43, 1.11], 0.21, [0.5, 0.95], 0.08, false, 0.32, 0.11, 14.0, 3.8, 0.65, 1.1, 0.01),
            e(SpriteKind::PoppyBluebell, [0.57, 1.12], 0.19, [0.5, 0.95], -0.09, true, 0.33, 0.10, 14.5, 3.8, 0.68, 3.5, 0.02),
            e(SpriteKind::FernFrond, [0.50, 1.14], 0.24, [0.5, 0.94], 0.04, false, 0.29, 0.12, 13.0, 4.0, 0.58, 2.3, -0.02),

            // === Layer 1: Back-flanking deep ferns & wildmeadow tufts (asymmetric & natural!) ===
            e(SpriteKind::FernFrond, [0.15, 1.05], 0.48, [0.5, 0.94], 0.24, false, 0.30, 0.17, 19.0, 4.2, 0.88, 0.3, -0.05),
            e(SpriteKind::FernFrond, [0.87, 1.06], 0.42, [0.5, 0.94], -0.26, true, 0.34, 0.16, 18.0, 4.1, 0.84, 1.7, -0.04),
            e(SpriteKind::PoppyBluebell, [0.27, 1.07], 0.31, [0.5, 0.95], 0.12, false, 0.38, 0.14, 24.0, 3.8, 1.15, 2.4, 0.03),
            e(SpriteKind::PoppyBluebell, [0.75, 1.06], 0.38, [0.5, 0.95], -0.10, true, 0.40, 0.15, 23.0, 3.7, 1.15, 0.9, 0.02),
            e(SpriteKind::RoseCluster, [0.00, 0.80], 0.46, [0.5, 0.92], 0.56, false, 0.42, 0.17, 16.0, 3.9, 0.78, 3.1, -0.04),
            e(SpriteKind::RoseCluster, [1.01, 0.74], 0.39, [0.5, 0.92], -0.52, true, 0.44, 0.16, 16.0, 3.9, 0.82, 4.5, 0.02),

            // === Layer 2: Mid-depth lush peonies & hydrangeas (wider open valley!) ===
            e(SpriteKind::PeonyHydrangea, [0.19, 1.08], 0.45, [0.5, 0.93], 0.15, false, 0.54, 0.17, 14.0, 3.6, 0.72, 1.2, 0.02),
            e(SpriteKind::PeonyHydrangea, [0.83, 1.07], 0.38, [0.5, 0.93], -0.14, true, 0.56, 0.16, 13.5, 3.5, 0.75, 2.8, -0.02),
            e(SpriteKind::FernFrond, [0.03, 1.06], 0.56, [0.5, 0.95], 0.38, false, 0.60, 0.19, 17.0, 4.0, 0.96, 5.1, -0.04),
            e(SpriteKind::FernFrond, [0.97, 1.07], 0.49, [0.5, 0.95], -0.32, true, 0.62, 0.18, 17.5, 4.0, 0.94, 0.6, -0.02),
            e(SpriteKind::PoppyBluebell, [0.35, 1.08], 0.25, [0.5, 0.95], 0.11, true, 0.64, 0.12, 25.0, 3.5, 1.22, 3.9, 0.03),
            e(SpriteKind::PoppyBluebell, [0.68, 1.09], 0.29, [0.5, 0.95], -0.12, false, 0.66, 0.13, 24.0, 3.6, 1.20, 1.5, -0.02),

            // === Layer 3: Asymmetric upper canopy hanging ivy & climbing roses ===
            e(SpriteKind::HangingVine, [0.05, -0.05], 0.52, [0.5, 0.05], -0.12, false, 0.68, 0.19, 10.5, 2.4, 1.05, 0.8, -0.03),
            e(SpriteKind::HangingVine, [0.18, -0.08], 0.33, [0.5, 0.05], 0.09, true, 0.65, 0.14, 12.0, 2.6, 1.15, 2.1, 0.02),
            e(SpriteKind::HangingVine, [0.94, -0.04], 0.42, [0.5, 0.05], 0.15, true, 0.70, 0.17, 10.0, 2.4, 1.08, 3.7, 0.01),

            // === Layer 4: Hero foreground enveloping roses & peonies (rich asymmetric frame!) ===
            e(SpriteKind::RoseCluster, [0.07, 1.07], 0.52, [0.5, 0.92], 0.18, false, 0.84, 0.22, 13.0, 3.4, 0.85, 0.4, 0.03),
            e(SpriteKind::RoseCluster, [0.93, 1.06], 0.45, [0.5, 0.92], -0.20, true, 0.86, 0.20, 13.2, 3.4, 0.82, 2.6, -0.02),
            e(SpriteKind::PeonyHydrangea, [-0.01, 1.09], 0.42, [0.5, 0.92], 0.26, true, 0.92, 0.18, 12.5, 3.3, 0.78, 4.1, 0.01),
            e(SpriteKind::PeonyHydrangea, [0.99, 1.08], 0.46, [0.5, 0.92], -0.21, false, 0.94, 0.19, 12.5, 3.3, 0.80, 1.9, 0.02),
            e(SpriteKind::PoppyBluebell, [0.16, 1.09], 0.30, [0.5, 0.95], -0.08, false, 0.96, 0.14, 22.0, 3.2, 1.25, 5.4, 0.02),
            e(SpriteKind::PoppyBluebell, [0.85, 1.09], 0.34, [0.5, 0.95], 0.09, true, 0.97, 0.14, 22.0, 3.2, 1.25, 3.0, -0.01),
        ];

        // Sort strictly back-to-front by Z-depth for genuine occlusion.
        entities.sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap_or(std::cmp::Ordering::Equal));

        Self {
            entities,
            sprite_aspects: [1.0; SPRITE_COUNT],
            last_cursor: None,
            castle_glow: 0.0,
            castle_boost: 0.0,
            shooting_star_t: 0.0,
            shooting_star_origin: [0.32, 0.14],
        }
    }

    /// Feed a live cursor move to physically brush through intersecting entities!
    pub fn apply_cursor_brush(&mut self, cx: f32, cy: f32, aspect: f32) {
        let Some(prev) = self.last_cursor else {
            self.last_cursor = Some([cx, cy]);
            return;
        };
        let vx = (cx - prev[0]).clamp(-0.08, 0.08);
        let vy = (cy - prev[1]).clamp(-0.08, 0.08);
        self.last_cursor = Some([cx, cy]);
        let speed = (vx * vx + vy * vy).sqrt();
        if speed < 1e-4 {
            return;
        }

        for ent in &mut self.entities {
            let center = ent.interactive_center(aspect);
            let dx = (cx - center[0]) * aspect;
            let dy = cy - center[1];
            let dist = (dx * dx + dy * dy).sqrt();
            let rad = ent.hit_radius * aspect.max(1.0) * 0.95;
            if dist < rad {
                let falloff = (1.0 - dist / rad).powi(2);
                let is_hanging = matches!(ent.kind, SpriteKind::HangingVine);
                let torque_sign = if is_hanging { -1.0 } else { 1.0 };
                // Apply gentle angular impulse around stem/root pivot + soft lateral push!
                ent.ang_vel += vx * torque_sign * 22.0 * falloff;
                ent.push_vel[0] += vx * 2.8 * falloff;
                ent.push_vel[1] += vy * 1.4 * falloff;
                ent.shimmer = (ent.shimmer + falloff * 0.85).min(1.0);
            }
        }
    }

    /// Click anywhere: parts surrounding flowers outward around their pivots, wakes castle windows,
    /// or launches a shooting star across the night sky!
    pub fn apply_click(&mut self, cx: f32, cy: f32, aspect: f32) {
        let cdx = cx - 0.635;
        let cdy = cy - 0.475;
        if cdx * cdx + cdy * cdy < 0.009 {
            self.castle_boost = 1.5;
        } else if cy < 0.34 {
            self.shooting_star_t = 0.001;
            self.shooting_star_origin = [cx.clamp(0.14, 0.80), cy.clamp(0.06, 0.24)];
        }

        for ent in &mut self.entities {
            let center = ent.interactive_center(aspect);
            let dx = (center[0] - cx) * aspect;
            let dy = center[1] - cy;
            let dist = (dx * dx + dy * dy).sqrt().max(0.001);
            let blast_rad = 0.44 * aspect.max(1.0) * 0.85;
            if dist < blast_rad {
                let falloff = (1.0 - dist / blast_rad).powi(2);
                let dir_x = dx / dist;
                let dir_y = dy / dist;
                let is_hanging = matches!(ent.kind, SpriteKind::HangingVine);
                let torque_sign = if is_hanging { -1.0 } else { 1.0 };
                ent.ang_vel += dir_x * torque_sign * 1.25 * falloff;
                ent.push_vel[0] += dir_x * 0.22 * falloff;
                ent.push_vel[1] += dir_y * 0.10 * falloff;
                ent.shimmer = (ent.shimmer + 0.85 * falloff).min(1.0);
            }
        }
    }

    /// Step every entity's independent damped spring physics (zero allocations!).
    pub fn update(&mut self, dt: f32, sim_time: f32, wind_val: f32, cursor: [f32; 2]) {
        let dt = dt.clamp(0.0, 0.05);

        // Chateau hover + click candlelight response
        let cdx = cursor[0] - 0.635;
        let cdy = cursor[1] - 0.475;
        let hover = (1.0 - (cdx * cdx + cdy * cdy).sqrt() / 0.13).clamp(0.0, 1.0);
        self.castle_boost *= (-dt * 0.52).exp();
        let target_glow = (hover * 1.0 + self.castle_boost).clamp(0.0, 1.6);
        self.castle_glow += (target_glow - self.castle_glow) * (1.0 - (-dt * 5.0).exp());

        if self.shooting_star_t > 0.0 {
            self.shooting_star_t += dt * 0.72;
            if self.shooting_star_t >= 1.0 {
                self.shooting_star_t = 0.0;
            }
        }

        for ent in &mut self.entities {
            // Gentle slow rolling breeze evaluated at each entity's own X coordinate!
            let spatial = sim_time * (0.50 + wind_val * 0.22) - ent.base_pos[0] * 3.1 + ent.phase;
            let gust = (spatial.sin() * 0.72 + (spatial * 1.85 + ent.phase).sin() * 0.28)
                * (0.018 + wind_val * 0.032)
                * ent.wind_gain;
            let target_angle = ent.base_rot + gust;

            let ang_acc = (target_angle - ent.angle) * ent.stiffness * 0.72 - ent.ang_vel * (ent.damping * 1.25);
            ent.ang_vel += ang_acc * dt;
            ent.angle += ent.ang_vel * dt;
            // Clamp extreme rotations so stems stay grounded naturally
            ent.angle = ent.angle.clamp(ent.base_rot - 0.36, ent.base_rot + 0.36);

            // Soft translational spring back to base root
            for axis in 0..2 {
                let acc = -ent.push[axis] * (ent.stiffness * 1.4) - ent.push_vel[axis] * (ent.damping * 1.4);
                ent.push_vel[axis] += acc * dt;
                ent.push[axis] = (ent.push[axis] + ent.push_vel[axis] * dt).clamp(-0.10, 0.10);
            }

            ent.shimmer *= (-dt * 1.4).exp();
        }
    }

    pub fn is_moving(&self) -> bool {
        self.shooting_star_t > 0.0
            || self.castle_boost > 0.05
            || self.entities.iter().any(|e| {
                e.ang_vel.abs() > 0.04 || e.push_vel[0].abs() > 0.01 || e.shimmer > 0.06
            })
    }

    pub fn build_instances(&self, aspect: f32, parallax: [f32; 2]) -> Vec<EntityInstance> {
        let mut out = Vec::with_capacity(self.entities.len());
        for ent in &self.entities {
            let spr_aspect = self.sprite_aspects[ent.kind as usize];
            let h = ent.height_frac;
            let w = (h * spr_aspect) / aspect.max(0.25);
            let px = parallax[0] * (0.18 + ent.depth * 0.95);
            let py = parallax[1] * (0.12 + ent.depth * 0.52);
            out.push(EntityInstance {
                pos_size: [ent.base_pos[0] + ent.push[0] + px, ent.base_pos[1] + ent.push[1] + py, w, h],
                anchor_rot_flip: [
                    ent.anchor[0],
                    ent.anchor[1],
                    ent.angle,
                    if ent.flip_x { -1.0 } else { 1.0 },
                ],
                meta: [ent.kind as u32 as f32, ent.depth, ent.shimmer, ent.warmth],
            });
        }
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn e(
    kind: SpriteKind,
    base_pos: [f32; 2],
    height_frac: f32,
    anchor: [f32; 2],
    base_rot: f32,
    flip_x: bool,
    depth: f32,
    hit_radius: f32,
    stiffness: f32,
    damping: f32,
    wind_gain: f32,
    phase: f32,
    warmth: f32,
) -> Entity {
    Entity {
        kind,
        base_pos,
        height_frac,
        anchor,
        base_rot,
        flip_x,
        depth,
        hit_radius,
        stiffness,
        damping,
        wind_gain,
        phase,
        warmth,
        angle: base_rot,
        ang_vel: 0.0,
        push: [0.0, 0.0],
        push_vel: [0.0, 0.0],
        shimmer: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_entities_sorted_and_react_independently() {
        let mut scene = EntityScene::new();
        for w in scene.entities.windows(2) {
            assert!(w[0].depth <= w[1].depth, "实体必须严格按深度从后往前排序");
        }
        // Poke far left rose cluster — left rose moves strongly, right rose stays almost calm!
        scene.apply_click(0.10, 0.80, 16.0 / 9.0);
        let left_ang = scene.entities.iter().find(|e| e.base_pos[0] < 0.15 && e.depth > 0.8).unwrap().ang_vel.abs();
        let right_ang = scene.entities.iter().find(|e| e.base_pos[0] > 0.85 && e.depth > 0.8).unwrap().ang_vel.abs();
        assert!(left_ang > 0.4, "被点击的左侧玫瑰应当获得角速度响应");
        assert!(right_ang < 0.01, "未受影响的对侧玫瑰不应联动变形");
    }

    #[test]
    fn test_click_chateau_and_sky() {
        let mut scene = EntityScene::new();
        scene.apply_click(0.635, 0.475, 16.0 / 9.0);
        scene.update(0.05, 1.0, 0.5, [0.635, 0.475]);
        assert!(scene.castle_glow > 0.25);

        scene.apply_click(0.32, 0.14, 16.0 / 9.0);
        scene.update(0.05, 1.0, 0.5, [0.32, 0.14]);
        assert!(scene.shooting_star_t > 0.0);
    }
}
