// 《风起的花坡》Linear HDR Background Shader — Fluid Domain-Warped Clouds & Rolling Gorge Mist!
// Outputs pure LINEAR HDR radiance (unified Halation + Vignette + single ACES in composite.wgsl).
//
// Why this looks genuinely ALIVE & FLUID (never stiff flat planks, never muddy noise dots):
//   1. 4-channel quintic C2 seamless FBM LUT enables 2-stage Inigo-Quilez domain warping:
//      clouds & valley mist curl, eddy, stretch, billow, and stream briskly across the sky & gorge!
//   2. Foreground dark pine crowns poke RAZOR-SHARP ABOVE the rolling mist (`pine_poke` mask)
//      so mist flows BEHIND the closer dark forest and wraps naturally around the distant chateau!
//   3. Cursor sweeps create a real swirling fluid wake through both sky clouds and valley mist!

struct SceneUniform {
    time_and_wind: vec4<f32>,
    parallax_and_cfg: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_color: vec4<f32>,
    shadow_tint: vec4<f32>,
    mist_color: vec4<f32>,
    light_and_disc: vec4<f32>,
    astro_and_particles: vec4<f32>,
    cursor_and_state: vec4<f32>,    // xy=cursor, z=castle_glow, w=pointer_energy
    shooting_star: vec4<f32>,       // xy=origin, z=progress, w=active
    sky_event: vec4<f32>,           // xy=origin, z=strength(0..1), w=is_lunar_ripple(0/1)
    impulses: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> u: SceneUniform;
@group(0) @binding(1) var noise_tex: texture_2d<f32>;
@group(0) @binding(2) var noise_samp: sampler;
@group(0) @binding(3) var scene_tex: texture_2d<f32>;
@group(0) @binding(4) var mask_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    let xy = p[idx];
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    out.uv = vec2<f32>(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
}

fn srgb_to_lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn lut4(p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(noise_tex, noise_samp, p, 0.0);
}

// Silky 2-stage Domain-Warped Fluid Smoke/Cloud density (curling tendrils, ZERO round blobs!)
// Returns vec2(density, fine_filament_highlight)
fn fluid_wisp(p: vec2<f32>, t: f32, speed: f32, swirl: vec2<f32>) -> vec2<f32> {
    let q0 = lut4(p + vec2<f32>(-t * speed * 0.65, t * speed * 0.14));
    let warp1 = (q0.rg - vec2<f32>(0.5)) * 0.34 + swirl;
    let q1 = lut4(p * 1.35 + warp1 + vec2<f32>(-t * speed * 1.15, -t * speed * 0.18));
    let warp2 = (q1.ga - vec2<f32>(0.5)) * 0.24;
    let fin = lut4(p * 1.70 + warp1 * 0.7 + warp2 + vec2<f32>(-t * speed * 1.55, t * speed * 0.09));
    let body = q1.r * 0.48 + fin.a * 0.32 + fin.b * 0.20;
    let filament = fin.b * 0.65 + q1.b * 0.35;
    return vec2<f32>(body, filament);
}

fn cover_uv(uv: vec2<f32>) -> vec2<f32> {
    let dims = vec2<f32>(textureDimensions(scene_tex));
    let tex_aspect = dims.x / max(dims.y, 1.0);
    let view_aspect = u.time_and_wind.z;
    var scale = vec2<f32>(1.0, 1.0);
    if view_aspect > tex_aspect {
        scale.y = tex_aspect / view_aspect;
    } else {
        scale.x = view_aspect / tex_aspect;
    }
    scale *= 0.96;
    return (uv - vec2<f32>(0.5)) * scale + vec2<f32>(0.5);
}

// Fluid vortex/wake impulse displacement (curves gently around cursor sweeps!)
fn impulse_displace(uv: vec2<f32>, weight: f32) -> vec2<f32> {
    var d = vec2<f32>(0.0, 0.0);
    let aspect = u.time_and_wind.z;
    for (var i = 0; i < 8; i++) {
        let imp = u.impulses[i];
        if imp.z > 0.005 {
            var delta = uv - imp.xy;
            delta.x *= aspect;
            let dist = length(delta);
            let ring = exp(-pow((dist - imp.w * 0.52) / (0.11 + imp.w * 0.25), 2.0));
            if dist > 0.001 {
                let rad_dir = delta / dist;
                // Add slight curl tangent so mist & clouds swirl organically instead of just pushing straight!
                let tan_dir = vec2<f32>(-rad_dir.y, rad_dir.x);
                let dir = rad_dir * 0.78 + tan_dir * 0.32;
                d += vec2<f32>(dir.x / aspect, dir.y) * imp.z * ring * weight * 0.024;
            }
        }
    }
    return d;
}

// Seamless dual-phase UV flow advection on real painted clouds & valley mist
fn sample_flow_advected(base_uv: vec2<f32>, flow_dir: vec2<f32>, speed: f32, t: f32) -> vec3<f32> {
    let cycle = t * speed;
    let p0 = fract(cycle);
    let p1 = fract(cycle + 0.5);
    let w = abs(2.0 * p0 - 1.0);
    let uv0 = clamp(base_uv - flow_dir * (p0 - 0.5), vec2<f32>(0.002), vec2<f32>(0.998));
    let uv1 = clamp(base_uv - flow_dir * (p1 - 0.5), vec2<f32>(0.002), vec2<f32>(0.998));
    let c0 = textureSampleLevel(scene_tex, noise_samp, uv0, 0.0).rgb;
    let c1 = textureSampleLevel(scene_tex, noise_samp, uv1, 0.0).rgb;
    return mix(c0, c1, w);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let t = u.time_and_wind.x;
    let wind = u.time_and_wind.y;
    let aspect = u.time_and_wind.z;
    let night = u.time_and_wind.w;
    let px = u.parallax_and_cfg.xy;
    let cur = u.cursor_and_state.xy;
    let castle_boost = u.cursor_and_state.z;
    let pointer_energy = u.cursor_and_state.w;
    let disc_pos = u.light_and_disc.zw;
    let light_dir = u.light_and_disc.xy;

    let sky_top_l = srgb_to_lin(u.sky_top.rgb);
    let sky_hor_l = srgb_to_lin(u.sky_horizon.rgb);
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);

    let base_uv = cover_uv(uv);
    let m0 = textureSampleLevel(mask_tex, noise_samp, clamp(base_uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0);
    let meadow_sway = m0.g;

    // Distant baroque chateau lock (~0.635, 0.475)
    let cdx_l = (uv.x - 0.635) / 0.085;
    let cdy_l = (uv.y - 0.475) / 0.075;
    let castle_solid = smoothstep(0.45, 1.15, length(vec2<f32>(cdx_l, cdy_l)));

    let bg_par = px * mix(0.008, 0.036, m0.a);
    let meadow_wave = vec2<f32>(
        sin(uv.x * 6.8 - t * (0.58 + wind * 0.38) + uv.y * 3.6) * 0.0022,
        cos(uv.y * 5.2 + t * 0.45) * 0.0007,
    ) * (0.35 + wind * 0.55) * meadow_sway * castle_solid;
    let brush = impulse_displace(uv, mix(0.25, 0.70, meadow_sway) * castle_solid);

    let sample_uv = clamp(base_uv + bg_par + meadow_wave + brush, vec2<f32>(0.002), vec2<f32>(0.998));
    let m = textureSampleLevel(mask_tex, noise_samp, sample_uv, 0.0);
    let raw_static = textureSampleLevel(scene_tex, noise_samp, sample_uv, 0.0).rgb;
    let static_lum = dot(raw_static, vec3<f32>(0.2126, 0.7152, 0.0722));
    let static_max = max(raw_static.r, max(raw_static.g, raw_static.b));
    let static_min = min(raw_static.r, min(raw_static.g, raw_static.b));
    let static_sat = select(0.0, (static_max - static_min) / static_max, static_max > 0.001);

    // ------------------------------------------------------------------
    // 1. Lively Dual-Phase Flow Advection on Real Painted Clouds & Gorge Mist
    // ------------------------------------------------------------------
    let wind_speed = 0.80 + wind * 0.85;
    let sky_flow_mask = smoothstep(0.24, 0.70, m.r) * (1.0 - smoothstep(0.27, 0.39, uv.y));
    let valley_band = smoothstep(0.32, 0.43, uv.y) * (1.0 - smoothstep(0.58, 0.70, uv.y));
    let painted_mist_mask = valley_band
        * smoothstep(0.11, 0.34, static_lum)
        * smoothstep(0.45, 0.16, static_sat)
        * (1.0 - m.r)
        * castle_solid;

    var raw = raw_static;
    if sky_flow_mask > 0.01 {
        let sky_flow = vec2<f32>(0.085 * wind_speed, 0.006) + brush * 2.2;
        let adv_sky = sample_flow_advected(sample_uv, sky_flow, 0.24, t);
        raw = mix(raw, adv_sky, sky_flow_mask * 0.94);
    }
    if painted_mist_mask > 0.01 {
        let curl_y = sin(uv.x * 7.5 - t * 0.7) * 0.014;
        let mist_flow = vec2<f32>(0.075 * wind_speed, curl_y) + brush * 2.8;
        let adv_mist = sample_flow_advected(sample_uv, mist_flow, 0.34, t);
        raw = mix(raw, adv_mist, painted_mist_mask * 0.90);
    }

    let lum = dot(raw, vec3<f32>(0.2126, 0.7152, 0.0722));

    // Unified linear split-tone cinema lighting (romantic French fairy-tale palette, zero muddy yellow!)
    let shadow_w = 1.0 - smoothstep(0.06, 0.46, lum);
    let high_w = smoothstep(0.24, 0.85, lum);
    let golden_factor = clamp((u.sun_color.w - 0.48) * 2.0, 0.0, 1.0) * (1.0 - smoothstep(0.50, 0.90, night));
    let dawn_cool = smoothstep(0.65, 0.95, u.shadow_tint.w) * (1.0 - night);

    let shadow_grade = mix(
        mix(vec3<f32>(0.72, 0.86, 1.04), shd_l * 1.85 + vec3<f32>(0.03, 0.035, 0.075), 0.68),
        vec3<f32>(0.045, 0.068, 0.175),
        night,
    );
    let high_grade = mix(
        mix(vec3<f32>(1.00, 1.02, 1.08), sun_l * 1.48 + vec3<f32>(0.14), 0.72),
        vec3<f32>(0.28, 0.36, 0.66),
        night,
    );

    var col = raw * mix(shadow_grade, high_grade, smoothstep(0.06, 0.68, lum));
    col = mix(col, col * vec3<f32>(0.86, 0.94, 1.18), dawn_cool * shadow_w * 0.50);
    // Romantic rose-pink & lavender twilight glow instead of muddy rust/yellow!
    col = mix(col, col * (vec3<f32>(1.06, 0.78, 0.96) + sun_l * 0.52), golden_factor * (0.30 + 0.34 * high_w) * (1.0 - dawn_cool * 0.68));
    col *= mix(1.0, 0.88, shadow_w * (0.30 + 0.40 * night));

    // Distant & midground painterly wildflower drifts across the rolling green slopes!
    // Seamlessly bridges foreground hero roses/peonies into the far valley & hills.
    if uv.y > 0.48 && m.r < 0.22 {
        let slope_band = smoothstep(0.50, 0.64, uv.y) * (1.0 - m.r * 3.0) * castle_solid;
        // Include sunlit grassy slopes & meadow ridges, excluding deep dark pine trunks
        let is_meadow = smoothstep(0.015, 0.085, lum) * smoothstep(-0.02, 0.08, raw.g - raw.b * 0.68);
        let drift_n = lut4(vec2<f32>(uv.x * 3.2 + 0.13, uv.y * 5.8 + 0.41));
        let micro_n = lut4(vec2<f32>(uv.x * 18.0 - 0.27, uv.y * 28.0 + 0.19));
        let patch_mask = smoothstep(0.34, 0.70, drift_n.r) * smoothstep(0.30, 0.72, micro_n.g);
        let speck = smoothstep(0.46, 0.86, micro_n.a) * (0.55 + 0.45 * drift_n.b);
        // Stronger on the open midground meadow (`uv.y > 0.70`), softer aerial tint further up the hills
        let near_slope_boost = mix(0.62, 1.15, smoothstep(0.58, 0.88, uv.y));
        let flower_w = clamp((patch_mask * 0.68 + speck * 0.62) * slope_band * is_meadow * near_slope_boost, 0.0, 0.82);
        if flower_w > 0.01 {
            // Soft fairy-tale palette: lavender, blush rose, pearl cream, gentle butter-yellow
            let c_lav = srgb_to_lin(vec3<f32>(0.78, 0.64, 0.96));
            let c_rose = srgb_to_lin(vec3<f32>(0.98, 0.66, 0.78));
            let c_cream = srgb_to_lin(vec3<f32>(0.99, 0.95, 0.91));
            let c_gold = srgb_to_lin(vec3<f32>(1.00, 0.90, 0.64));
            var fl_col = mix(c_lav, c_rose, smoothstep(0.28, 0.72, drift_n.g));
            fl_col = mix(fl_col, c_cream, smoothstep(0.52, 0.82, micro_n.b) * 0.72);
            fl_col = mix(fl_col, c_gold, smoothstep(0.68, 0.90, micro_n.r) * 0.38);
            // Aerial perspective blends distant slope blossoms softly into mist & lighting
            let far_fade = smoothstep(0.92, 0.50, uv.y);
            let lit_fl = fl_col * mix(high_grade, sun_l * 1.18 + vec3<f32>(0.18), 0.42);
            let aerial_fl = mix(lit_fl, mist_l * 0.96, far_fade * 0.36);
            col = mix(col, aerial_fl, flower_w * mix(0.76, 0.46, night));
        }
    }

    // Gentle sunlit patches drifting slowly across the hillside meadow
    let dap_uv = vec2<f32>(uv.x * 1.6 - t * 0.022 * wind_speed, uv.y * 2.1 - t * 0.006);
    let dappled = smoothstep(0.42, 0.80, lut4(dap_uv).r) * (1.0 - m.r) * (1.0 - night);
    col += raw * sun_l * dappled * 0.24;

    // Sky atmosphere base
    let sky_grad = mix(sky_top_l, sky_hor_l, pow(smoothstep(0.0, 0.54, uv.y), 1.15));
    let sky_blend = m.r * clamp(0.40 + night * 0.46 + golden_factor * 0.38, 0.0, 0.86);
    col = mix(col, sky_grad * (0.38 + 1.05 * lum), sky_blend);

    // Sun / moon glow, crescent moon, twinkling stars & shooting star
    var d_disc = uv - disc_pos;
    d_disc.x *= aspect;
    let disc_dist = length(d_disc);
    let glow_mask = smoothstep(0.72, 0.12, uv.y) * (0.22 + 0.78 * m.r);
    col += sun_l * exp(-disc_dist * 2.4) * u.sky_top.w * glow_mask * mix(0.55, 0.16, night);

    if u.astro_and_particles.x > 0.02 && m.r > 0.16 {
        let moon_r = 0.030;
        let moon = 1.0 - smoothstep(moon_r * 0.78, moon_r * 1.08, disc_dist);
        let cut = length(d_disc - vec2<f32>(moon_r * 0.38, -moon_r * 0.12));
        let crescent = moon * smoothstep(moon_r * 0.68, moon_r * 0.96, cut);
        let halo = exp(-disc_dist * 8.5) * 0.26 + exp(-disc_dist * 3.0) * 0.07;
        col += srgb_to_lin(vec3<f32>(0.90, 0.94, 1.0)) * (crescent * 1.18 + halo) * u.astro_and_particles.x * m.r;
    }

    if u.astro_and_particles.y > 0.02 && m.r > 0.30 && uv.y < 0.52 {
        let star_grid = floor(uv * vec2<f32>(148.0 * aspect, 98.0));
        let sr = hash21(star_grid);
        if sr > 0.985 {
            let cell = fract(uv * vec2<f32>(148.0 * aspect, 98.0)) - 0.5;
            var cd = uv - cur;
            cd.x *= aspect;
            let cur_boost = 1.0 + exp(-dot(cd, cd) * 28.0) * pointer_energy * 2.2;
            let twinkle = 0.48 + 0.52 * sin(t * (1.7 + sr * 4.5) + sr * 60.0);
            let s = exp(-dot(cell, cell) * 90.0) * twinkle * cur_boost;
            col += vec3<f32>(0.92, 0.96, 1.0) * s * m.r * (1.0 - smoothstep(0.24, 0.48, uv.y)) * u.astro_and_particles.y * 1.25;
        }
    }

    // ------------------------------------------------------------------
    // 2. Fluid Domain-Warped Billowing Sky Clouds (morphing, curling, directional-lit!)
    // ------------------------------------------------------------------
    if m.r > 0.08 && uv.y < 0.44 {
        let sky_env = smoothstep(0.08, 0.55, m.r) * (1.0 - smoothstep(0.25, 0.43, uv.y));
        var cur_sd = uv - cur;
        cur_sd.x *= aspect;
        let sky_wake = 1.0 - smoothstep(0.24, 0.03, length(cur_sd)) * pointer_energy * 0.65;

        let cp = vec2<f32>(uv.x * 1.35 + px.x * 0.025, uv.y * 2.60 + 0.10);
        let cw = fluid_wisp(cp, t, 0.052 * wind_speed, -brush * 4.5);
        // Directional top-sunlit cloud relief using a quick offset sample!
        let cw_lit = fluid_wisp(cp + vec2<f32>(-light_dir.x * 0.04, 0.045), t, 0.052 * wind_speed, -brush * 4.5);
        let density = smoothstep(0.45, 0.78, cw.x) * (0.68 + 0.32 * cw.y);
        let self_shadow = clamp((cw.x - cw_lit.x) * 4.5 + 0.54, 0.0, 1.0);

        let cloud_shd = mix(shd_l * 1.35 + sky_top_l * 0.52, sky_top_l * 0.82, night);
        let cloud_hi = mix(
            mix(sky_hor_l * 1.18, sun_l * 1.55, 0.42 + golden_factor * 0.36),
            sky_hor_l * 1.16 + vec3<f32>(0.08, 0.13, 0.24),
            night,
        );
        let c_col = mix(cloud_shd, cloud_hi, self_shadow);
        let c_alpha = clamp(density * sky_env * sky_wake * 0.28, 0.0, 0.30);
        col = mix(col, c_col, c_alpha);
    }

    // ------------------------------------------------------------------
    // 3. Terrain-Occluded Rolling Sea of Valley Mist (silky curling tendrils!)
    //    Dark foreground pine crowns poke RAZOR-SHARP ABOVE the mist (`pine_poke`)!
    //    NEVER draws horizontal straight bars! Curls & eddies rapidly in wind!
    // ------------------------------------------------------------------
    if uv.y > 0.30 && uv.y < 0.74 {
        // Depth-aware terrain mask:
        //   - Upper gorge (y ~ 0.36..0.54): mist hugs distant ridges & wraps around chateau base
        //   - Lower pine rim (y ~ 0.54..0.72): dark near pine crowns (`static_lum < 0.075`) poke THROUGH the mist!
        let gorge_y = smoothstep(0.32, 0.44, uv.y) * (1.0 - smoothstep(0.58, 0.72, uv.y));
        let lower_zone = smoothstep(0.50, 0.64, uv.y);
        let pine_poke = mix(1.0, smoothstep(0.035, 0.145, static_lum), lower_zone * 0.88);
        // Keep the central valley & baroque chateau corridor clear from frame 0!
        let chateau_roof_clear = smoothstep(0.05, 0.16, length(vec2<f32>((uv.x - 0.635) * aspect, (uv.y - 0.46) * 1.3)));
        let center_view_clear = smoothstep(0.08, 0.28, abs(uv.x - 0.52));
        let terrain_mask = gorge_y * (1.0 - m.r * 0.94) * pine_poke
            * (0.18 + 0.82 * chateau_roof_clear)
            * (0.42 + 0.58 * center_view_clear);

        var cur_md = uv - cur;
        cur_md.x *= aspect;
        let mist_wake = 1.0 - smoothstep(0.24, 0.03, length(cur_md)) * pointer_energy * 0.78;

        // Follow the natural V-basin slope slightly so tendrils curl organically into the valley!
        let slope_y = uv.y - abs(uv.x - 0.52) * 0.14;
        let mp_far = vec2<f32>(uv.x * 1.65 + px.x * 0.025, slope_y * 3.8 + 0.15);
        let mp_near = vec2<f32>(uv.x * 2.35 + px.x * 0.055, slope_y * 4.4 + 0.62);

        let w_far = fluid_wisp(mp_far, t, 0.042 * wind_speed, -brush * 4.2);
        let w_near = fluid_wisp(mp_near, t, 0.068 * wind_speed, -brush * 6.0);

        let d_far = smoothstep(0.46, 0.82, w_far.x) * (0.62 + 0.38 * w_far.y);
        let d_near = smoothstep(0.50, 0.86, w_near.x) * (0.55 + 0.45 * w_near.y);

        // Luminous silky mist tint (pearl-lavender in daytime, silver-indigo moonlight at night!)
        let mist_base = mix(
            mix(mist_l * 1.10, sun_l * 1.18, 0.24 + golden_factor * 0.24),
            mix(mist_l * 1.14, vec3<f32>(0.22, 0.28, 0.52), 0.42),
            night,
        );
        let a_far = clamp(d_far * terrain_mask * mist_wake * u.mist_color.w * 0.24, 0.0, 0.22);
        let a_near = clamp(d_near * terrain_mask * mist_wake * u.mist_color.w * 0.18, 0.0, 0.16);

        col = mix(col, mist_base * (0.88 + 0.30 * w_far.y), a_far);
        col = mix(col, mist_base * (0.94 + 0.32 * w_near.y), a_near);
    }

    if u.shooting_star.w > 0.5 && uv.y < 0.54 {
        let p = u.shooting_star.z;
        let head = u.shooting_star.xy + vec2<f32>(0.34, 0.16) * p;
        var rel = uv - head;
        rel.x *= aspect;
        let tdir = normalize(vec2<f32>(0.34 * aspect, 0.16));
        let along = dot(rel, -tdir);
        let perp = abs(dot(rel, vec2<f32>(-tdir.y, tdir.x)));
        if along >= -0.008 && along <= 0.22 {
            let fade = (1.0 - smoothstep(0.0, 0.22, max(along, 0.0))) * smoothstep(0.0, 0.12, p) * (1.0 - smoothstep(0.75, 1.0, p));
            let streak = exp(-perp * perp * 320000.0) * fade;
            let orb = exp(-dot(rel, rel) * 18000.0) * smoothstep(0.0, 0.10, p) * (1.0 - smoothstep(0.78, 1.0, p));
            col += srgb_to_lin(vec3<f32>(1.0, 0.96, 0.88)) * (streak * 1.55 + orb * 2.4) * (0.30 + 0.70 * night);
        }
    }

    // Slanting breathing god rays during dawn & dusk
    let ray_str = u.sun_color.w;
    if ray_str > 0.04 {
        let ray_proj = (uv.x - disc_pos.x) * 0.82 - (uv.y - disc_pos.y) * (disc_pos.x - 0.5) * 1.08;
        let rays = pow(max(sin(ray_proj * 20.0 + t * 0.28) * 0.5 + 0.5, 0.0), 5.0)
            * exp(-abs(uv.x - disc_pos.x) * 1.25)
            * (1.0 - smoothstep(0.20, 0.86, uv.y));
        col += sun_l * rays * ray_str * mix(0.30, 0.04, night);
    }

    // Interactive daytime cloud-parting sunbeam OR soft natural moonlight bloom
    if u.sky_event.z > 0.01 {
        let se_pos = u.sky_event.xy;
        let se_str = u.sky_event.z;
        var se_d = uv - se_pos;
        se_d.x *= aspect;
        if u.sky_event.w > 0.5 {
            let dist = length(se_d);
            let bloom = (exp(-dist * 3.6) * 0.50 + exp(-dist * 1.5) * 0.16) * se_str;
            col += srgb_to_lin(vec3<f32>(0.86, 0.92, 1.0)) * bloom * (0.40 + 0.60 * m.r);
        } else {
            let cloud_glow = exp(-length(se_d) * 3.4) * se_str * 0.72;
            let beam_proj = (uv.x - se_pos.x) * 0.86 - (uv.y - se_pos.y) * 0.35;
            let shaft = exp(-pow(beam_proj / (0.09 + max(uv.y - se_pos.y, 0.0) * 0.28), 2.0))
                * smoothstep(se_pos.y - 0.04, se_pos.y + 0.14, uv.y)
                * (1.0 - smoothstep(0.60, 0.96, uv.y));
            let rays = 0.62 + 0.38 * sin(beam_proj * 36.0 + t * 0.5);
            col += sun_l * (cloud_glow + shaft * rays * se_str * 0.44);
        }
    }

    // Distant baroque chateau HDR candlelight windows
    let castle_vis = max(u.parallax_and_cfg.w * night, castle_boost * 0.95);
    if castle_vis > 0.02 {
        let fl_a = 0.74 + 0.26 * sin(t * 1.55) * sin(t * 0.67 + 0.8);
        let fl_b = 0.68 + 0.32 * sin(t * 1.92 + 2.1);
        let cpos = vec2<f32>(0.635, 0.475) + px * 0.008;
        let w1 = vec2<f32>((uv.x - (cpos.x - 0.008)) * aspect, uv.y - (cpos.y + 0.008));
        let w2 = vec2<f32>((uv.x - (cpos.x + 0.007)) * aspect, uv.y - (cpos.y + 0.005));
        let w3 = vec2<f32>((uv.x - cpos.x) * aspect, uv.y - (cpos.y - 0.006));
        let w4 = vec2<f32>((uv.x - (cpos.x - 0.015)) * aspect, uv.y - (cpos.y + 0.013));
        let w5 = vec2<f32>((uv.x - (cpos.x + 0.014)) * aspect, uv.y - (cpos.y + 0.012));
        let base_p = exp(-dot(w1, w1) * 30000.0) * fl_a + exp(-dot(w2, w2) * 34000.0) * fl_b + exp(-dot(w3, w3) * 38000.0) * fl_a * 0.82;
        let extra_p = (exp(-dot(w4, w4) * 32000.0) * fl_b + exp(-dot(w5, w5) * 30000.0) * fl_a) * castle_boost;
        let aura = exp(-dot(w3, w3) * (2200.0 - min(castle_boost, 1.0) * 900.0)) * (0.09 + castle_boost * 0.26);
        col += srgb_to_lin(vec3<f32>(1.0, 0.76, 0.38)) * (base_p * (1.25 + castle_boost * 1.2) + extra_p * 1.55 + aura) * castle_vis;
    }

    // Soft diffused air warmth on click
    var click_warmth = 0.0;
    for (var i = 0; i < 8; i++) {
        let imp = u.impulses[i];
        if imp.z > 0.02 {
            var rd = uv - imp.xy;
            rd.x *= aspect;
            click_warmth += exp(-dot(rd, rd) * 28.0) * imp.z;
        }
    }
    if click_warmth > 0.005 {
        col += mix(sun_l, srgb_to_lin(vec3<f32>(1.0, 0.90, 0.68)), 0.45) * min(click_warmth, 0.85) * mix(0.08, 0.16, night);
    }

    // Pure LINEAR HDR output (unified Halation + Vignette + ACES runs once in composite.wgsl!)
    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}
