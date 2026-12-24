// 《风起的花坡》Unobstructed Clean Background Layer Shader (v2 Entity Architecture)
// Renders ONLY the open sky, misty gorge, windswept meadow & locked baroque chateau (~0.642, 0.365)
// behind our 22 independent foreground botanical entities so parting ANY rose reveals real meadow!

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

fn lut_noise(p: vec2<f32>) -> f32 {
    return textureSampleLevel(noise_tex, noise_samp, p, 0.0).r;
}

fn lut_fbm(p: vec2<f32>) -> f32 {
    var n = lut_noise(p) * 0.58 + lut_noise(p * 2.07 + vec2<f32>(0.37, 0.71)) * 0.28;
    if u.parallax_and_cfg.z >= 1.5 {
        n += lut_noise(p * 4.19 - vec2<f32>(0.19, 0.43)) * 0.14;
    }
    return n;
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

fn impulse_displace(uv: vec2<f32>, weight: f32) -> vec2<f32> {
    var d = vec2<f32>(0.0, 0.0);
    let aspect = u.time_and_wind.z;
    for (var i = 0; i < 8; i++) {
        let imp = u.impulses[i];
        if imp.z > 0.005 {
            var delta = uv - imp.xy;
            delta.x *= aspect;
            let dist = length(delta);
            let ring = exp(-pow((dist - imp.w * 0.52) / (0.10 + imp.w * 0.24), 2.0));
            if dist > 0.001 {
                let dir = delta / dist;
                d += vec2<f32>(dir.x / aspect, dir.y) * imp.z * ring * weight * 0.020;
            }
        }
    }
    return d;
}

fn tone_map_aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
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

    let sky_top_l = srgb_to_lin(u.sky_top.rgb);
    let sky_hor_l = srgb_to_lin(u.sky_horizon.rgb);
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);

    let base_uv = cover_uv(uv);
    let m0 = textureSampleLevel(mask_tex, noise_samp, clamp(base_uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0);
    let meadow_sway = m0.g;

    // Gentle distant parallax + meadow grass wind wave (chateau locked rigidly!)
    let cdx_l = (uv.x - 0.635) / 0.09;
    let cdy_l = (uv.y - 0.475) / 0.08;
    let castle_solid = smoothstep(0.42, 1.12, length(vec2<f32>(cdx_l, cdy_l)));

    let bg_par = px * mix(0.008, 0.036, m0.a);
    let meadow_wave = vec2<f32>(
        sin(uv.x * 8.5 - t * (1.35 + wind * 0.85) + uv.y * 4.2) * 0.0042,
        cos(uv.y * 6.0 + t * 0.9) * 0.0012,
    ) * (0.4 + wind * 0.7) * meadow_sway * castle_solid;
    let brush = impulse_displace(uv, mix(0.18, 0.65, meadow_sway) * castle_solid);

    let sample_uv = clamp(base_uv + bg_par + meadow_wave + brush, vec2<f32>(0.002), vec2<f32>(0.998));
    let m = textureSampleLevel(mask_tex, noise_samp, sample_uv, 0.0);
    let raw = textureSampleLevel(scene_tex, noise_samp, sample_uv, 0.0).rgb;
    let lum = dot(raw, vec3<f32>(0.2126, 0.7152, 0.0722));

    // Exact same split-tone cinema grading curve as `entity.wgsl`
    let shadow_w = 1.0 - smoothstep(0.06, 0.46, lum);
    let high_w = smoothstep(0.24, 0.85, lum);
    let golden_factor = clamp((u.sun_color.w - 0.50) * 2.1, 0.0, 1.0) * (1.0 - smoothstep(0.50, 0.90, night));
    let dawn_cool = smoothstep(0.65, 0.95, u.shadow_tint.w) * (1.0 - night);

    let shadow_grade = mix(
        mix(vec3<f32>(0.68, 0.84, 0.94), shd_l * 1.9 + vec3<f32>(0.02, 0.025, 0.05), 0.72),
        vec3<f32>(0.035, 0.058, 0.145),
        night,
    );
    let high_grade = mix(
        mix(vec3<f32>(0.98, 1.04, 1.08), sun_l * 1.55 + vec3<f32>(0.12), 0.78),
        vec3<f32>(0.24, 0.35, 0.60),
        night,
    );

    var col = raw * mix(shadow_grade, high_grade, smoothstep(0.06, 0.68, lum));
    col = mix(col, col * vec3<f32>(0.84, 0.94, 1.18), dawn_cool * shadow_w * 0.55);
    col = mix(col, col * (vec3<f32>(1.18, 0.64, 0.56) + sun_l * 0.65), golden_factor * (0.34 + 0.38 * high_w) * (1.0 - dawn_cool * 0.72));
    col *= mix(1.0, 0.84, shadow_w * (0.35 + 0.45 * night));

    // Shimmering dappled sunlight gliding across the open meadow
    let dap_n = lut_noise(vec2<f32>(uv.x * 1.9 + t * 0.012, uv.y * 2.3 - t * 0.006));
    let dappled = smoothstep(0.46, 0.82, dap_n) * (1.0 - m.r) * (1.0 - night);
    col += raw * sun_l * dappled * 0.28;

    // ------------------------------------------------------------------
    // Living Sky Atmosphere + 2-Layer Sculpted Moving Clouds (reuses 256x256 LUT!)
    // Clouds visibly drift across the sky, softly veil the moon, and swirl around the cursor!
    // ------------------------------------------------------------------
    let sky_grad = mix(sky_top_l, sky_hor_l, pow(smoothstep(0.0, 0.54, uv.y), 1.15));
    let sky_blend = m.r * clamp(0.42 + night * 0.46 + golden_factor * 0.40, 0.0, 0.88);
    col = mix(col, sky_grad * (0.38 + 1.05 * lum), sky_blend);

    // Subtle veiled crescent moon & twinkling stars inside open sky (BEHIND moving clouds & vines!)
    var d_disc = uv - disc_pos;
    d_disc.x *= aspect;
    let disc_dist = length(d_disc);
    let glow_mask = smoothstep(0.72, 0.12, uv.y) * (0.22 + 0.78 * m.r);
    col += sun_l * exp(-disc_dist * 2.4) * u.sky_top.w * glow_mask * mix(0.50, 0.14, night);

    if u.astro_and_particles.x > 0.02 && m.r > 0.16 {
        let moon_r = 0.032;
        let moon = 1.0 - smoothstep(moon_r * 0.78, moon_r * 1.08, disc_dist);
        let cut = length(d_disc - vec2<f32>(moon_r * 0.38, -moon_r * 0.12));
        let crescent = moon * smoothstep(moon_r * 0.68, moon_r * 0.96, cut);
        let halo = exp(-disc_dist * 10.5) * 0.24 + exp(-disc_dist * 3.5) * 0.07;
        col += srgb_to_lin(vec3<f32>(0.88, 0.93, 1.0)) * (crescent * 0.82 + halo) * u.astro_and_particles.x * m.r;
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
            col += vec3<f32>(0.84, 0.91, 1.0) * s * m.r * (1.0 - smoothstep(0.24, 0.48, uv.y)) * u.astro_and_particles.y * 0.90;
        }
    }

    // Drifting multi-layer volumetric sky clouds (drifts right -> left or left -> right with wind!)
    if m.r > 0.06 && uv.y < 0.52 {
        let wind_flow = 0.75 + wind * 0.75;
        let sky_band = m.r * (1.0 - smoothstep(0.32, 0.50, uv.y));
        let cur_sky_d = length(vec2<f32>((uv.x - cur.x) * aspect, uv.y - cur.y));
        let sky_part = 1.0 - smoothstep(0.24, 0.04, cur_sky_d) * pointer_energy * 0.62;

        // Layer A: High wispy cirrus drifting smoothly
        let c_uv_hi = vec2<f32>(uv.x * 1.15 - t * 0.024 * wind_flow + px.x * 0.02, uv.y * 2.4 + 0.12)
            - brush * 2.6;
        let c_hi = smoothstep(0.42, 0.80, lut_fbm(c_uv_hi));

        // Layer B: Lower sculpted billowing cloud deck with directional sunlit top & cool base shadow!
        let c_uv_lo = vec2<f32>(uv.x * 1.55 - t * 0.046 * wind_flow + px.x * 0.035, uv.y * 2.8 + 0.48 + sin(uv.x * 3.0 - t * 0.15) * 0.03)
            - brush * 3.8;
        let c_lo_raw = lut_fbm(c_uv_lo);
        let c_lo = smoothstep(0.44, 0.78, c_lo_raw);
        let c_lo_lit_sample = lut_fbm(c_uv_lo - vec2<f32>(u.light_and_disc.x * 0.035, -0.04));
        let cloud_relief = clamp((c_lo_raw - c_lo_lit_sample) * 3.2 + 0.52, 0.0, 1.0);

        let cloud_dark = mix(shd_l * 1.45 + sky_top_l * 0.45, sky_top_l * 0.85, night);
        let cloud_bright = mix(
            mix(sky_hor_l * 1.15, sun_l * 1.45, 0.42 + golden_factor * 0.35),
            sky_hor_l * 1.10 + vec3<f32>(0.06, 0.09, 0.16),
            night,
        );
        let cloud_col = mix(cloud_dark, cloud_bright, cloud_relief);

        let hi_alpha = clamp(c_hi * sky_band * sky_part * 0.32, 0.0, 0.36);
        let lo_alpha = clamp(c_lo * sky_band * sky_part * 0.52, 0.0, 0.54);
        col = mix(col, mix(cloud_bright, mist_l, 0.35), hi_alpha);
        col = mix(col, cloud_col, lo_alpha);
    }

    // Graceful shooting star on night sky click (occluded naturally behind vines!)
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
            col += srgb_to_lin(vec3<f32>(0.98, 0.94, 0.86)) * (streak * 1.15 + orb * 1.8) * (0.28 + 0.72 * night);
        }
    }

    // ------------------------------------------------------------------
    // 3-Layer Flowing Mountain Fog & Gorge Mist Rivers (unmistakably alive!)
    // Flows steadily around the distant chateau, across the dark pines, and parts under cursor!
    // ------------------------------------------------------------------
    let fog_speed = 0.78 + wind * 0.85;
    let cur_mist_d = length(vec2<f32>((uv.x - cur.x) * aspect, uv.y - cur.y));
    let mist_part = 1.0 - smoothstep(0.24, 0.04, cur_mist_d) * pointer_energy * 0.78;

    // River 1: Upper ridge mist drifting around the chateau & far mountains
    let fog1_uv = vec2<f32>(uv.x * 1.35 - t * 0.036 * fog_speed + px.x * 0.025, uv.y * 2.2 + 0.18 + sin(uv.x * 4.0 + t * 0.3) * 0.025) - brush * 2.8;
    let fog1_n = smoothstep(0.32, 0.78, lut_fbm(fog1_uv));
    let fog1_band = exp(-pow((uv.y - 0.44) / 0.095, 2.0));

    // River 2: Deep valley billowing fog river flowing faster across the shadowed pines
    let fog2_uv = vec2<f32>(uv.x * 1.85 - t * 0.062 * fog_speed + px.x * 0.05, uv.y * 2.4 + 0.56 - sin(uv.x * 5.2 - t * 0.42) * 0.035) - brush * 3.8;
    let fog2_n = smoothstep(0.30, 0.76, lut_fbm(fog2_uv) * 0.72 + lut_noise(fog2_uv * 2.1 + vec2<f32>(t * 0.03, 0.2)) * 0.28);
    let fog2_band = exp(-pow((uv.y - 0.55) / 0.105, 2.0));

    // River 3: Soft translucent ground mist wisps skimming over the open green hillside
    let fog3_uv = vec2<f32>(uv.x * 2.20 - t * 0.082 * fog_speed + px.x * 0.08, uv.y * 2.6 + 0.84) - brush * 4.5;
    let fog3_n = smoothstep(0.44, 0.84, lut_noise(fog3_uv));
    let fog3_band = exp(-pow((uv.y - 0.67) / 0.095, 2.0));

    let fog_a1 = clamp(fog1_n * fog1_band * mist_part * u.mist_color.w * 0.52, 0.0, 0.48);
    let fog_a2 = clamp(fog2_n * fog2_band * mist_part * u.mist_color.w * 0.62, 0.0, 0.56);
    let fog_a3 = clamp(fog3_n * fog3_band * mist_part * u.mist_color.w * 0.34, 0.0, 0.30);

    let mist_lit = mix(mist_l, mix(mist_l, sun_l, 0.30), (1.0 - night) * (0.4 + 0.6 * golden_factor));
    col = mix(col, mist_lit * 0.95, fog_a1);
    col = mix(col, mist_lit, fog_a2);
    col = mix(col, mist_lit * 1.05, fog_a3);

    // Slanting golden/rose god rays during dawn & dusk
    let ray_str = u.sun_color.w;
    if ray_str > 0.04 {
        let ray_proj = (uv.x - disc_pos.x) * 0.82 - (uv.y - disc_pos.y) * (disc_pos.x - 0.5) * 1.08;
        let rays = pow(max(sin(ray_proj * 20.0 + t * 0.12) * 0.5 + 0.5, 0.0), 5.0)
            * exp(-abs(uv.x - disc_pos.x) * 1.25)
            * (1.0 - smoothstep(0.20, 0.86, uv.y));
        col += sun_l * rays * ray_str * mix(0.28, 0.04, night);
    }

    // Interactive daytime cloud-parting sunbeam breakthrough OR night lunar halo ripple!
    if u.sky_event.z > 0.01 {
        let se_pos = u.sky_event.xy;
        let se_str = u.sky_event.z;
        var se_d = uv - se_pos;
        se_d.x *= aspect;
        if u.sky_event.w > 0.5 {
            // Silvery expanding lunar halo ripple across night clouds
            let dist = length(se_d);
            let ring_r = (1.0 - se_str) * 0.45 + 0.04;
            let ring = exp(-pow((dist - ring_r) / 0.028, 2.0)) * se_str;
            let glow = exp(-dist * 5.2) * se_str * 0.45;
            col += srgb_to_lin(vec3<f32>(0.84, 0.91, 1.0)) * (ring * 0.65 + glow) * (0.35 + 0.65 * m.r);
        } else {
            // Daytime cloud parting: warm golden breakthrough shaft pouring down into the valley!
            let cloud_glow = exp(-length(se_d) * 3.4) * se_str * 0.72;
            let beam_proj = (uv.x - se_pos.x) * 0.86 - (uv.y - se_pos.y) * 0.35;
            let shaft = exp(-pow(beam_proj / (0.09 + max(uv.y - se_pos.y, 0.0) * 0.28), 2.0))
                * smoothstep(se_pos.y - 0.04, se_pos.y + 0.14, uv.y)
                * (1.0 - smoothstep(0.60, 0.96, uv.y));
            let rays = 0.62 + 0.38 * sin(beam_proj * 36.0 + t * 0.4);
            col += sun_l * (cloud_glow + shaft * rays * se_str * 0.44);
        }
    }

    // Distant baroque chateau candlelight windows (positioned accurately at ~0.635, 0.475)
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
        let aura = exp(-dot(w3, w3) * (2200.0 - min(castle_boost, 1.0) * 900.0)) * (0.07 + castle_boost * 0.24);
        col += srgb_to_lin(vec3<f32>(1.0, 0.74, 0.36)) * (base_p * (0.90 + castle_boost * 1.1) + extra_p * 1.25 + aura) * castle_vis;
    }

    // Soft breeze ripple shimmer ring wherever user clicks
    var ripple_glow = 0.0;
    for (var i = 0; i < 8; i++) {
        let imp = u.impulses[i];
        if imp.z > 0.02 {
            var rd = uv - imp.xy;
            rd.x *= aspect;
            let ring = exp(-pow((length(rd) - imp.w * 0.52) / 0.018, 2.0));
            ripple_glow += ring * imp.z;
        }
    }
    if ripple_glow > 0.005 {
        col += mix(sun_l, srgb_to_lin(vec3<f32>(1.0, 0.90, 0.68)), 0.45) * min(ripple_glow, 1.1) * mix(0.18, 0.32, night);
    }

    let vp = uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.42, 0.98, length(vp * vec2<f32>(1.06, 1.0))) * mix(0.22, 0.38, night);
    col = tone_map_aces(max(col, vec3<f32>(0.0)) * vign * mix(1.32, 1.38, night) * u.sky_horizon.w);
    return vec4<f32>(col, 1.0);
}
