// 《风起的花坡》Cinema-Grade 2.5D Live-Relighting Shader
// Pure linear color space (`scene_tex` is `Rgba8UnormSrgb`, target is sRGB):
//   - Real filmic contrast curve (deep velvet shadows, luminous crisp highlights — NO milky haze!)
//   - Unmistakably distinct theatrical color grading across all 5 periods:
//       清晨 (cool sapphire shadows + peach-gold low sunbeams + glistening dewdrops)
//       上午 (crisp airy emerald & luminous sapphire sky)
//       下午 (rich honey-gold dappled sunlight & warm forest shadows)
//       黄昏 (dramatic molten amber/rose-gold horizon + royal violet shadows + glowing rim petals)
//       夜晚 (deep velvety midnight indigo + veiled slender crescent moon + twinkling stars + pinpoint castle lights)
//   - Subtle 2.5D depth parallax (`fx_mask.A`) + wind wave & mouse brush-aside (`fx_mask.G`)

struct SceneUniform {
    time_and_wind: vec4<f32>,       // x=time, y=wind, z=aspect, w=night_factor
    parallax_and_cfg: vec4<f32>,    // x=px, y=py, z=quality(0/1/2), w=distant_ember
    sky_top: vec4<f32>,             // xyz=perceptual sRGB color, w=sun_glow
    sky_horizon: vec4<f32>,         // xyz=perceptual sRGB color, w=exposure
    sun_color: vec4<f32>,           // xyz=perceptual sRGB color, w=god_ray_strength
    ambient_color: vec4<f32>,       // xyz=perceptual sRGB color, w=backlight_strength
    shadow_tint: vec4<f32>,         // xyz=perceptual sRGB color, w=dew_sparkle
    mist_color: vec4<f32>,          // xyz=perceptual sRGB color, w=mist_density
    light_and_disc: vec4<f32>,      // xy=light_dir, zw=disc_pos
    astro_and_particles: vec4<f32>, // x=moon, y=star, z=firefly, w=petal
    cursor_and_state: vec4<f32>,
    shooting_star: vec4<f32>,
    sky_event: vec4<f32>,
    impulses: array<vec4<f32>, 8>,  // xy=uv, z=strength, w=radius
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
    let q = u.parallax_and_cfg.z;
    var n = lut_noise(p) * 0.58;
    n += lut_noise(p * 2.07 + vec2<f32>(0.37, 0.71)) * 0.28;
    if q >= 1.5 {
        n += lut_noise(p * 4.19 - vec2<f32>(0.19, 0.43)) * 0.14;
    }
    return n;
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
            let ring = exp(-pow((dist - imp.w * 0.52) / (0.095 + imp.w * 0.26), 2.0));
            let push = imp.z * ring * weight;
            if dist > 0.001 {
                let dir = delta / dist;
                d += vec2<f32>(dir.x / aspect, dir.y) * push * 0.044;
            }
        }
    }
    return d;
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
    scale *= 0.942;
    return (uv - vec2<f32>(0.5)) * scale + vec2<f32>(0.5);
}

// ACES Filmic tone mapping: keeps shadows rich and velvety while smoothly rolling highlights
fn tone_map_aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let t = u.time_and_wind.x;
    let wind = u.time_and_wind.y;
    let aspect = u.time_and_wind.z;
    let night = u.time_and_wind.w;
    let px = u.parallax_and_cfg.xy;
    let light_dir = u.light_and_disc.xy;
    let disc_pos = u.light_and_disc.zw;

    // Convert perceptual sRGB keyframe colors to linear once
    let sky_top_l = srgb_to_lin(u.sky_top.rgb);
    let sky_hor_l = srgb_to_lin(u.sky_horizon.rgb);
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);

    // Sample control mask & apply subtle depth parallax + organic wind waves + cursor brush
    let base_uv = cover_uv(uv);
    let m0 = textureSampleLevel(mask_tex, noise_samp, clamp(base_uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0);
    let depth = m0.a;
    let sway_mask = m0.g;

    let par_offset = px * mix(0.010, 0.115, depth);
    // Noticeable, organic wind sway: gentle rolling gusts + individual botanical flutter.
    // Sky & distant chateau stay anchored (`sway_mask` ~ 0); foreground roses/peonies/ferns breathe vividly!
    let sway_curve = pow(clamp(sway_mask, 0.0, 1.0), 1.15);
    let wave_a = sin(uv.x * 6.8 - t * (1.45 + wind * 0.95) + uv.y * 3.4);
    let wave_b = cos(uv.y * 6.2 + t * (1.15 + wind * 0.65) - uv.x * 4.5);
    let micro = sin(uv.x * 19.0 + uv.y * 14.0 + t * (2.8 + wind * 1.4)) * 0.25;
    let gust_disp = vec2<f32>(
        (wave_a * 0.0078 + wave_b * 0.0026 + micro * 0.0022),
        (wave_b * 0.0032 - wave_a * 0.0014),
    ) * (0.42 + wind * 0.85) * sway_curve;
    let brush_disp = impulse_displace(uv, sway_curve);

    let sample_uv = clamp(base_uv + par_offset + gust_disp + brush_disp, vec2<f32>(0.002), vec2<f32>(0.998));
    let m = textureSampleLevel(mask_tex, noise_samp, sample_uv, 0.0);
    let raw = textureSampleLevel(scene_tex, noise_samp, sample_uv, 0.0).rgb;
    let lum = dot(raw, vec3<f32>(0.2126, 0.7152, 0.0722));

    // Subtle pseudo-normal painted relief shading
    let eps = vec2<f32>(0.0020, 0.0020 * aspect);
    let lum_r = dot(textureSampleLevel(scene_tex, noise_samp, clamp(sample_uv + vec2<f32>(eps.x, 0.0), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let lum_u = dot(textureSampleLevel(scene_tex, noise_samp, clamp(sample_uv - vec2<f32>(0.0, eps.y), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let grad = vec2<f32>(lum - lum_r, lum - lum_u) * 5.8;
    let relief = clamp(dot(grad, light_dir), -0.4, 0.5);

    // ------------------------------------------------------------------
    // Split-tone cinematic 5-period relighting (DISTINCT per time of day!)
    //   Shadows take cool/rich period tint; highlights catch vivid sun/moon color!
    // ------------------------------------------------------------------
    let shadow_w = 1.0 - smoothstep(0.06, 0.46, lum);
    let highlight_w = smoothstep(0.24, 0.85, lum);
    // Dusk/dawn strength: peaks sharply around 6:30 and 18:30 (where god_ray_strength is high & night is low-mid)
    let golden_factor = clamp((u.sun_color.w - 0.50) * 2.1, 0.0, 1.0) * (1.0 - smoothstep(0.50, 0.90, night));

    // Base shadow/highlight split-grade (preserves velvet darks & gives unmistakable per-period mood!)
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

    // Apply split-tone + unmistakable dusk/dawn temperature separation
    let dawn_cool = smoothstep(0.65, 0.95, u.shadow_tint.w) * (1.0 - night);
    var col = raw * mix(shadow_grade, high_grade, smoothstep(0.06, 0.68, lum));
    col = mix(col, col * vec3<f32>(0.84, 0.94, 1.18), dawn_cool * shadow_w * 0.55);
    col = mix(col, col * (vec3<f32>(1.18, 0.64, 0.56) + sun_l * 0.65), golden_factor * (0.34 + 0.38 * highlight_w) * (1.0 - dawn_cool * 0.72));

    // Preserve velvet chiaroscuro without crushing flowers
    col *= mix(1.0, 0.84, shadow_w * (0.35 + 0.45 * night));

    // Directional brushstroke relief bounce
    col += raw * sun_l * max(relief, 0.0) * mix(0.42, 0.22, night) * (1.0 - m.r * 0.7);

    // Shimmering dappled sunlight drifting gently across the meadow in daytime
    let dap_n = lut_noise(vec2<f32>(uv.x * 1.9 + t * 0.012, uv.y * 2.3 - t * 0.006));
    let dappled = smoothstep(0.46, 0.82, dap_n) * (1.0 - m.r) * (1.0 - night);
    col += raw * sun_l * dappled * 0.32;

    // Velvety flower petal backlight SSS at dawn/dusk + gentle moonlit silver glow at night
    col += raw * sun_l * m.b * u.ambient_color.w * (0.28 + 0.38 * golden_factor) * (1.0 - night * 0.75);
    if night > 0.05 {
        let petal_lift = raw * vec3<f32>(0.20, 0.26, 0.42) * m.b * night * 0.72;
        let moon_rim = max(relief, 0.0) * m.b * vec3<f32>(0.26, 0.36, 0.62) * night * 0.45;
        col += petal_lift + moon_rim;
    }

    // ------------------------------------------------------------------
    // Dramatic open-sky transformation (dawn peach / midday sapphire / dusk violet-amber / night indigo)
    // ------------------------------------------------------------------
    let sky_grad = mix(sky_top_l, sky_hor_l, pow(smoothstep(0.0, 0.56, uv.y), 1.15));
    let sky_blend = m.r * clamp(0.42 + night * 0.46 + golden_factor * 0.40, 0.0, 0.88);
    // Modulate sky gradient by original cloud texture luminance so painted clouds stay rich & volumetric!
    col = mix(col, sky_grad * (0.38 + 1.05 * lum), sky_blend);

    // Sun / moon atmospheric halo behind distant misty hills
    var d_disc = uv - disc_pos;
    d_disc.x *= aspect;
    let disc_dist = length(d_disc);
    let glow_mask = smoothstep(0.76, 0.14, uv.y) * (0.25 + 0.75 * m.r);
    col += sun_l * exp(-disc_dist * 2.4) * u.sky_top.w * glow_mask * mix(0.55, 0.14, night);

    // Veiled, delicate slender crescent moon seamlessly blended behind wispy night clouds
    if u.astro_and_particles.x > 0.02 && m.r > 0.18 {
        let moon_r = 0.032;
        let moon = 1.0 - smoothstep(moon_r * 0.78, moon_r * 1.08, disc_dist);
        let cut = length(d_disc - vec2<f32>(moon_r * 0.38, -moon_r * 0.12));
        let crescent = moon * smoothstep(moon_r * 0.68, moon_r * 0.96, cut);
        let cloud_veil = 0.55 + 0.45 * lut_noise(vec2<f32>(uv.x * 2.4 + t * 0.006, uv.y * 3.0));
        let halo = exp(-disc_dist * 10.5) * 0.24 + exp(-disc_dist * 3.5) * 0.06;
        let moon_col = srgb_to_lin(vec3<f32>(0.88, 0.93, 1.0));
        col += moon_col * (crescent * 0.72 + halo) * cloud_veil * u.astro_and_particles.x * m.r;
    }

    // Fine delicate twinkling stars only inside open night sky
    if u.astro_and_particles.y > 0.02 && m.r > 0.35 && uv.y < 0.52 {
        let star_grid = floor(uv * vec2<f32>(148.0 * aspect, 98.0));
        let sr = hash21(star_grid);
        if sr > 0.986 {
            let cell = fract(uv * vec2<f32>(148.0 * aspect, 98.0)) - 0.5;
            let twinkle = 0.48 + 0.52 * sin(t * (1.7 + sr * 4.5) + sr * 60.0);
            let s = exp(-dot(cell, cell) * 90.0) * twinkle;
            let fade = m.r * (1.0 - smoothstep(0.24, 0.48, uv.y));
            col += vec3<f32>(0.82, 0.89, 1.0) * s * fade * u.astro_and_particles.y * 0.88;
        }
    }

    // Restrained, silky drifting valley mist ribbons (NO milky wash over foreground!)
    let mist_uv_a = vec2<f32>(uv.x * 1.25 + t * 0.015 * (0.6 + wind * 0.45) + px.x * 0.05, uv.y * 1.7 + 0.15);
    let mist_uv_b = vec2<f32>(uv.x * 1.90 - t * 0.011 * (0.6 + wind * 0.45) + px.x * 0.08, uv.y * 2.1 + 0.55);
    let mist_n = lut_fbm(mist_uv_a) * 0.65 + lut_noise(mist_uv_b) * 0.35;
    let valley_band = exp(-pow((uv.y - 0.49) / 0.13, 2.0)) * (1.0 - smoothstep(0.25, 0.82, m.a));
    let mist_alpha = clamp(mist_n * valley_band * u.mist_color.w * 0.28, 0.0, 0.30);
    col = mix(col, mist_l, mist_alpha);

    // Sculpted slanting golden/rose god rays during dawn & dusk
    let ray_str = u.sun_color.w;
    if ray_str > 0.04 {
        let ray_proj = (uv.x - disc_pos.x) * 0.82 - (uv.y - disc_pos.y) * (disc_pos.x - 0.5) * 1.08;
        let rays = pow(max(sin(ray_proj * 20.0 + t * 0.12) * 0.5 + 0.5, 0.0), 5.0)
            * exp(-abs(uv.x - disc_pos.x) * 1.25)
            * (1.0 - smoothstep(0.20, 0.86, uv.y));
        col += sun_l * rays * ray_str * mix(0.28, 0.04, night);
    }

    // Crisp dawn/morning dewdrop micro-sparkles on sunlit petals
    let dew_amt = u.shadow_tint.w;
    if dew_amt > 0.15 && m.b > 0.22 {
        let dg = floor(uv * vec2<f32>(104.0 * aspect, 66.0));
        let dr = hash21(dg);
        if dr > 0.968 {
            let cell = fract(uv * vec2<f32>(104.0 * aspect, 66.0)) - 0.5;
            let glint = pow(max(sin(t * (2.6 + dr * 3.0) + dr * 40.0) * 0.5 + 0.5, 0.0), 9.0);
            let sp = exp(-dot(cell, cell) * 130.0) * glint * m.b * smoothstep(0.16, 0.52, lum);
            col += sun_l * sp * dew_amt * 0.95;
        }
    }

    // Ultra-subtle pinpoint warm castle window lights inside the distant baroque chateau (~0.630, 0.305)
    let ember_amt = u.parallax_and_cfg.w;
    if ember_amt > 0.01 && night > 0.15 {
        let flicker_a = 0.74 + 0.26 * sin(t * 1.55) * sin(t * 0.67 + 0.8);
        let flicker_b = 0.68 + 0.32 * sin(t * 1.92 + 2.1);
        let w1 = uv - (vec2<f32>(0.622, 0.312) + px * 0.014);
        let w2 = uv - (vec2<f32>(0.636, 0.308) + px * 0.014);
        let w3 = uv - (vec2<f32>(0.629, 0.295) + px * 0.014);
        let a = vec2<f32>(w1.x * aspect, w1.y);
        let b = vec2<f32>(w2.x * aspect, w2.y);
        let c = vec2<f32>(w3.x * aspect, w3.y);
        let pin = exp(-dot(a, a) * 28000.0) * flicker_a
            + exp(-dot(b, b) * 34000.0) * flicker_b
            + exp(-dot(c, c) * 38000.0) * flicker_a * 0.82;
        let aura = exp(-dot(a, a) * 2400.0) * 0.08;
        col += srgb_to_lin(vec3<f32>(1.0, 0.74, 0.36)) * (pin * 0.90 + aura) * ember_amt * night;
    }

    // Cinematic subtle vignette & ACES Filmic finish (linear -> hardware sRGB encodes once!)
    let vp = uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.42, 0.98, length(vp * vec2<f32>(1.06, 1.0))) * mix(0.22, 0.38, night);
    col = tone_map_aces(max(col, vec3<f32>(0.0)) * vign * mix(1.32, 1.38, night) * u.sky_horizon.w);
    return vec4<f32>(col, 1.0);
}
