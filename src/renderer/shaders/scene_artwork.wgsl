// 《风起的花坡》Cinematic Textured 2.5D Live-Relighting Shader
// Works 100% in linear color space (`scene_tex` is `Rgba8UnormSrgb`, render target is sRGB):
//   ZERO double-gamma! Preserves every painted brushstroke, dewdrop, and botanical detail.
//
// Features:
//   - Cover-fit aspect-preserving framing with safe parallax margin (no black borders)
//   - Depth-weighted 2.5D parallax (`fx_mask.A`) + natural wind wave & mouse brush-aside (`fx_mask.G`)
//   - Real-time 5-period relighting (清晨 / 上午 / 下午 / 黄昏 / 夜晚)
//   - Pseudo-normal directional brushstroke relief lighting
//   - Flower petal dusk backlight SSS translucency & dawn dewdrop sparkle (`fx_mask.B`)
//   - Flowing layered valley mist (256x256 tileable noise LUT) + slanting god rays
//   - Open-sky stars & crescent moon at night (`fx_mask.R`) + faint distant mystery ember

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

// Compute cursor brush-aside + breeze ripple displacement in UV space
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
                d += vec2<f32>(dir.x / aspect, dir.y) * push * 0.022;
            }
        }
    }
    return d;
}

// Cover-fit viewport UV into the artwork texture with gentle zoom margin so sway never hits border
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
    // 4.2% bleed margin for parallax + wind motion
    scale *= 0.958;
    return (uv - vec2<f32>(0.5)) * scale + vec2<f32>(0.5);
}

fn tone_map_soft(x: vec3<f32>) -> vec3<f32> {
    // Gentle Filmic roll-off that preserves delicate painterly highlights without flattening shadows
    return x / (x + vec3<f32>(0.68)) * 1.62;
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
    let amb_l = srgb_to_lin(u.ambient_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);

    // 1. Sample control mask at unwarped cover UV
    let base_uv = cover_uv(uv);
    let m0 = textureSampleLevel(mask_tex, noise_samp, clamp(base_uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0);
    let sky_mask = m0.r;
    let sway_mask = m0.g;
    let flower_mask = m0.b;
    let depth = m0.a;

    // 2. Gentle 2.5D depth parallax + organic wind wave + mouse brush-aside displacement
    let par_offset = px * mix(0.012, 0.095, depth);
    let wave_a = sin(uv.x * 7.5 - t * (1.25 + wind * 0.90) + uv.y * 3.8);
    let wave_b = cos(uv.y * 5.2 + t * (0.95 + wind * 0.55) - uv.x * 4.1);
    let gust_disp = vec2<f32>(wave_a * 0.0038 + wave_b * 0.0014, wave_b * 0.0018) * (0.35 + wind * 0.75) * sway_mask;
    let brush_disp = impulse_displace(uv, sway_mask);

    let sample_uv = clamp(base_uv + par_offset + gust_disp + brush_disp, vec2<f32>(0.002), vec2<f32>(0.998));
    let m = textureSampleLevel(mask_tex, noise_samp, sample_uv, 0.0);
    let raw = textureSampleLevel(scene_tex, noise_samp, sample_uv, 0.0).rgb;
    let lum = dot(raw, vec3<f32>(0.2126, 0.7152, 0.0722));

    // 3. Subtle pseudo-normal relief shading from painted luminance gradient
    let eps = vec2<f32>(0.0022, 0.0022 * aspect);
    let lum_r = dot(textureSampleLevel(scene_tex, noise_samp, clamp(sample_uv + vec2<f32>(eps.x, 0.0), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let lum_u = dot(textureSampleLevel(scene_tex, noise_samp, clamp(sample_uv - vec2<f32>(0.0, eps.y), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let grad = vec2<f32>(lum - lum_r, lum - lum_u) * 5.2;
    let relief = clamp(dot(grad, light_dir), -0.35, 0.45);

    // 4. Five-period atmospheric relighting (linear space, preserving delicate painting contrast!)
    //    Daytime (morning/afternoon) keeps the painting luminous and faithful;
    //    Dawn warms highlights + cool misty shadows;
    //    Dusk adds dramatic rose-gold rim & lavender shadows;
    //    Night shifts smoothly into velvety moonlit indigo WITHOUT crushing flowers to black!
    let day_weight = 1.0 - night;
    let period_tint = mix(
        mix(vec3<f32>(0.96, 0.99, 1.02), sun_l * 1.45 + vec3<f32>(0.32), 0.34),
        mix(shd_l * 1.65 + vec3<f32>(0.025, 0.042, 0.095), vec3<f32>(0.16, 0.24, 0.46), 0.35),
        night,
    );

    var col = raw * period_tint;

    // Gentle directional sunlight / moonlight bounce on painted texture relief
    let light_gain = mix(0.28, 0.14, night);
    col += raw * sun_l * max(relief, 0.0) * light_gain * (1.0 - m.r * 0.7);

    // Delicate dappled sunlight slowly gliding across the meadow during daytime/afternoon
    let dap_n = lut_noise(vec2<f32>(uv.x * 1.85 + t * 0.012, uv.y * 2.2 - t * 0.006));
    let dappled = smoothstep(0.45, 0.80, dap_n) * (1.0 - m.r) * day_weight * (1.0 - u.sun_color.w * 0.35);
    col += raw * sun_l * dappled * 0.24;

    // Flower petal magic: soft backlight SSS glow at dawn/dusk + gentle moonlit visibility at night!
    let sss = raw * sun_l * m.b * u.ambient_color.w * (0.22 + 0.26 * (1.0 - night));
    col += sss;
    if night > 0.05 {
        // Keep foreground roses/peonies softly ethereal under silver moonlight
        let moon_rim = max(relief, 0.0) * m.b * vec3<f32>(0.22, 0.32, 0.56) * night;
        col += raw * vec3<f32>(0.14, 0.19, 0.32) * m.b * night + moon_rim * 0.38;
    }

    // 5. Open-sky atmosphere transformation (stars, moon, aurora-soft dusk/dawn gradient)
    let sky_grad = mix(sky_top_l, sky_hor_l, smoothstep(0.0, 0.52, uv.y));
    let sky_blend = m.r * mix(0.30, 0.76, max(night, u.sun_color.w * 0.48));
    col = mix(col, sky_grad * (0.65 + 0.55 * lum), sky_blend);

    // Soft sun / moon atmospheric halo behind distant hills
    var d_disc = uv - disc_pos;
    d_disc.x *= aspect;
    let disc_dist = length(d_disc);
    let glow_mask = smoothstep(0.75, 0.15, uv.y) * (0.38 + 0.62 * m.r);
    col += sun_l * exp(-disc_dist * 2.8) * u.sky_top.w * glow_mask * mix(0.34, 0.16, night);

    // Soft crescent moon peeking gently through open night sky
    if u.astro_and_particles.x > 0.02 && m.r > 0.25 {
        let moon_r = 0.036;
        let moon = 1.0 - smoothstep(moon_r * 0.80, moon_r * 1.08, disc_dist);
        let cut = length(d_disc - vec2<f32>(moon_r * 0.44, -moon_r * 0.14));
        let crescent = moon * smoothstep(moon_r * 0.70, moon_r * 0.96, cut);
        col += srgb_to_lin(vec3<f32>(0.93, 0.96, 1.0)) * crescent * u.astro_and_particles.x * m.r * 0.92;
    }

    // Delicate twinkling stars only inside open sky mask at night
    if u.astro_and_particles.y > 0.02 && m.r > 0.35 && uv.y < 0.52 {
        let star_grid = floor(uv * vec2<f32>(128.0 * aspect, 86.0));
        let sr = hash21(star_grid);
        if sr > 0.985 {
            let cell = fract(uv * vec2<f32>(128.0 * aspect, 86.0)) - 0.5;
            let twinkle = 0.52 + 0.48 * sin(t * (1.7 + sr * 4.2) + sr * 60.0);
            let s = exp(-dot(cell, cell) * 72.0) * twinkle;
            let fade = m.r * (1.0 - smoothstep(0.24, 0.50, uv.y));
            col += vec3<f32>(0.78, 0.86, 1.0) * s * fade * u.astro_and_particles.y * 0.95;
        }
    }

    // 6. Flowing ethereal valley mist ribbons (256x256 tileable noise LUT, zero heavy ALU!)
    let mist_uv_a = vec2<f32>(uv.x * 1.25 + t * 0.015 * (0.6 + wind * 0.45) + px.x * 0.05, uv.y * 1.7 + 0.15);
    let mist_uv_b = vec2<f32>(uv.x * 1.90 - t * 0.011 * (0.6 + wind * 0.45) + px.x * 0.08, uv.y * 2.1 + 0.55);
    let mist_n = lut_fbm(mist_uv_a) * 0.65 + lut_noise(mist_uv_b) * 0.35;
    let valley_band = exp(-pow((uv.y - 0.50) / 0.17, 2.0)) * (1.0 - m.a * 0.72);
    let mist_alpha = clamp(mist_n * valley_band * u.mist_color.w * 0.36, 0.0, 0.42);
    col = mix(col, mist_l, mist_alpha);

    // Subtle slanting golden/rose god rays during dawn, afternoon & dusk
    let ray_str = u.sun_color.w;
    if ray_str > 0.04 {
        let ray_proj = (uv.x - disc_pos.x) * 0.85 - (uv.y - disc_pos.y) * (disc_pos.x - 0.5) * 1.1;
        let rays = pow(max(sin(ray_proj * 22.0 + t * 0.14) * 0.5 + 0.5, 0.0), 4.5)
            * exp(-abs(uv.x - disc_pos.x) * 1.35)
            * (1.0 - smoothstep(0.18, 0.88, uv.y));
        col += sun_l * rays * ray_str * mix(0.20, 0.05, night);
    }

    // 7. Delicate morning dewdrop sparkles glinting softly on lit flower highlights
    let dew_amt = u.shadow_tint.w;
    if dew_amt > 0.15 && m.b > 0.25 {
        let dg = floor(uv * vec2<f32>(92.0 * aspect, 58.0));
        let dr = hash21(dg);
        if dr > 0.968 {
            let cell = fract(uv * vec2<f32>(92.0 * aspect, 58.0)) - 0.5;
            let glint = pow(max(sin(t * (2.6 + dr * 3.0) + dr * 40.0) * 0.5 + 0.5, 0.0), 8.0);
            let sp = exp(-dot(cell, cell) * 110.0) * glint * m.b * smoothstep(0.18, 0.55, lum);
            col += sun_l * sp * dew_amt * 0.85;
        }
    }

    // 8. Faint mysterious distant castle/manor candlelight hidden deep inside the valley mist
    let ember_amt = u.parallax_and_cfg.w;
    if ember_amt > 0.01 {
        let epos = vec2<f32>(0.642, 0.405) + px * 0.018;
        var ed = uv - epos;
        ed.x *= aspect;
        let pulse = 0.72 + 0.28 * sin(t * 1.35) * sin(t * 0.57 + 1.4);
        let eglow = exp(-dot(ed, ed) * 480.0) * 0.30 + exp(-dot(ed, ed) * 6500.0) * 0.95;
        col += srgb_to_lin(vec3<f32>(1.0, 0.72, 0.34)) * eglow * pulse * ember_amt * (0.08 + 0.92 * night);
    }

    // 9. Soft vignette & exposure polish (linear -> hardware sRGB encodes cleanly ONCE!)
    let vp = uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.45, 0.98, length(vp * vec2<f32>(1.05, 1.0))) * mix(0.18, 0.34, night);
    col = tone_map_soft(max(col, vec3<f32>(0.0)) * vign * mix(0.95, 0.82, night) * u.sky_horizon.w);
    return vec4<f32>(col, 1.0);
}
