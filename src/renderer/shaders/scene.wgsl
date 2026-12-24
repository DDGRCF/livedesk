// 《风起的花坡》Single-Pass Cinematic 2.5D Layered Scene Shader
// Layers:
//   L0: Sky, stars/moon/sun, distant misty ridges & deep forest silhouettes (optional faint mystery ember)
//   L1: Flowing valley mist (256x256 tileable noise LUT) + subtle diagonal god rays
//   L2: Rolling wild flower hills (open, primal, mysterious midground) with shifting dappled light & wind waves
//   L3: Lush enveloping foreground floral canopy (roses, peonies, hydrangeas, bluebells, daisies, ferns)
//       with strong parallax, petal backlight SSS translucency, morning dew sparkle & mouse brush-aside physics

struct SceneUniform {
    time_and_wind: vec4<f32>,       // x=time, y=wind, z=aspect, w=night_factor
    parallax_and_cfg: vec4<f32>,    // x=px, y=py, z=quality(0/1/2), w=distant_ember
    sky_top: vec4<f32>,             // xyz=color, w=sun_glow
    sky_horizon: vec4<f32>,         // xyz=color, w=exposure
    sun_color: vec4<f32>,           // xyz=color, w=god_ray_strength
    ambient_color: vec4<f32>,       // xyz=color, w=backlight_strength
    shadow_tint: vec4<f32>,         // xyz=color, w=dew_sparkle
    mist_color: vec4<f32>,          // xyz=color, w=mist_density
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

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    // Fullscreen triangle (zero vertex buffer overhead)
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    let xy = p[idx];
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    // UV: (0,0) top-left, (1,1) bottom-right
    out.uv = vec2<f32>(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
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
    if q >= 0.5 {
        n += lut_noise(p * 2.03 + vec2<f32>(0.37, 0.71)) * 0.28;
    } else {
        n += lut_noise(p * 1.9 + vec2<f32>(0.31, 0.53)) * 0.22;
    }
    if q >= 1.5 {
        n += lut_noise(p * 4.11 - vec2<f32>(0.19, 0.43)) * 0.14;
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
            let ring = exp(-pow((dist - imp.w * 0.55) / (0.095 + imp.w * 0.28), 2.0));
            let push = imp.z * ring * weight;
            if dist > 0.001 {
                let dir = delta / dist;
                d += vec2<f32>(dir.x / aspect, dir.y) * push * 0.032;
            }
        }
    }
    return d;
}

// Curated fairy-tale flower palette (cream, champagne, blush, rose, lavender, butter yellow)
fn flower_palette(id: f32) -> vec3<f32> {
    let t = fract(id * 7.31);
    if t < 0.18 {
        return vec3<f32>(0.97, 0.94, 0.87); // 奶油白
    } else if t < 0.34 {
        return vec3<f32>(0.95, 0.84, 0.62); // 香槟金
    } else if t < 0.52 {
        return vec3<f32>(0.95, 0.72, 0.77); // 柔粉
    } else if t < 0.68 {
        return vec3<f32>(0.84, 0.42, 0.52); // 玫瑰红
    } else if t < 0.84 {
        return vec3<f32>(0.76, 0.68, 0.92); // 淡紫/薰衣草紫
    }
    return vec3<f32>(0.96, 0.89, 0.56); // 鹅黄
}

// Stylized layered botanical blossom (gives painted rose/peony/hydrangea petals, never plastic circles)
fn render_blossom(
    uv: vec2<f32>,
    center: vec2<f32>,
    radius: f32,
    petals: f32,
    rot: f32,
    tint: vec3<f32>,
    light_dir: vec2<f32>,
) -> vec4<f32> {
    let aspect = u.time_and_wind.z;
    var p = uv - center;
    p.x *= aspect;
    let dist = length(p);
    if dist > radius * 1.25 {
        return vec4<f32>(0.0);
    }

    let ang = atan2(p.y, p.x) + rot;
    let lobe = 0.78 + 0.22 * cos(ang * petals);
    let inner_lobe = 0.62 + 0.20 * cos(ang * (petals + 1.0) + 0.8);
    let r = dist / radius;

    let outer_alpha = 1.0 - smoothstep(lobe * 0.90, lobe * 1.06, r);
    if outer_alpha <= 0.001 {
        return vec4<f32>(0.0);
    }

    let inner_ring = 1.0 - smoothstep(inner_lobe * 0.44, inner_lobe * 0.62, r);
    let core = 1.0 - smoothstep(0.14, 0.26, r);

    let ndir = normalize(p + vec2<f32>(1e-4));
    let ndotl = dot(vec2<f32>(ndir.x, -ndir.y), light_dir) * 0.5 + 0.5;
    let edge_sss = smoothstep(0.45, 0.98, r) * u.ambient_color.w;

    // Painted petal layering: deeper core crease, luminous petal rim
    let crease = 0.76 + 0.24 * cos(ang * petals);
    var col = tint * (0.62 + 0.36 * ndotl) * crease;
    col = mix(col, tint * 0.74, inner_ring * 0.32);
    col += u.sun_color.rgb * edge_sss * 0.24;

    // Soft stamen center in champagne-gold
    let stamen_col = mix(vec3<f32>(0.96, 0.80, 0.38), u.sun_color.rgb, 0.25);
    col = mix(col, stamen_col, core * 0.82);

    // Subtle morning dew highlight speck on upper-lit petal
    let dew_pos = vec2<f32>(0.24, -0.28) * radius;
    let dew = exp(-pow(length(p - dew_pos) / (radius * 0.14), 2.0)) * u.shadow_tint.w;
    col += u.sun_color.rgb * dew * 0.65;

    return vec4<f32>(col, outer_alpha);
}

// Draw organic swaying fern/grass/stem frond anchored at bottom or side edge
fn blade_mask(uv: vec2<f32>, root: vec2<f32>, height: f32, lean: f32, width: f32, sway: f32) -> f32 {
    let aspect = u.time_and_wind.z;
    let dy = root.y - uv.y;
    if dy < -0.02 || dy > height {
        return 0.0;
    }
    let t = clamp(dy / height, 0.0, 1.0);
    let curve_x = root.x + (lean + sway) * t * t * 0.14;
    let half_w = width * (1.0 - t * 0.88) / aspect;
    let dx = abs(uv.x - curve_x);
    return 1.0 - smoothstep(half_w * 0.65, half_w * 1.15, dx);
}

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

    // ------------------------------------------------------------------
    // L0: Sky, stars, moon/sun glow, far misty mountains & ancient forest
    // ------------------------------------------------------------------
    let sky_uv = uv + px * 0.012;
    let grad = smoothstep(0.0, 0.66, sky_uv.y);
    var col = mix(u.sky_top.rgb, u.sky_horizon.rgb, pow(grad, 1.25));

    // Soft atmospheric cloud wisps from tileable LUT
    let cloud_n = lut_fbm(vec2<f32>(sky_uv.x * 1.3 + t * 0.008, sky_uv.y * 2.1 + 0.1));
    let cloud_band = smoothstep(0.05, 0.25, sky_uv.y) * (1.0 - smoothstep(0.45, 0.72, sky_uv.y));
    col = mix(col, mix(u.mist_color.rgb, u.sun_color.rgb, 0.35), smoothstep(0.48, 0.85, cloud_n) * cloud_band * 0.28);

    // Sun/moon ambient glow
    var d_disc = sky_uv - disc_pos;
    d_disc.x *= aspect;
    let disc_dist = length(d_disc);
    col += u.sun_color.rgb * exp(-disc_dist * 3.1) * u.sky_top.w * 0.55;
    col += u.sun_color.rgb * exp(-disc_dist * 14.0) * u.sky_top.w * 0.75;

    // Soft crescent moon at dusk/night
    if u.astro_and_particles.x > 0.01 {
        let moon_r = 0.044;
        let moon = 1.0 - smoothstep(moon_r * 0.85, moon_r * 1.08, disc_dist);
        let cut = length(d_disc - vec2<f32>(moon_r * 0.42, -moon_r * 0.16));
        let crescent = moon * smoothstep(moon_r * 0.72, moon_r * 0.96, cut);
        col += vec3<f32>(0.90, 0.93, 1.0) * crescent * u.astro_and_particles.x * 1.1;
    }

    // Subtle twinkling stars at night
    if u.astro_and_particles.y > 0.01 && sky_uv.y < 0.56 {
        let star_grid = floor(sky_uv * vec2<f32>(110.0 * aspect, 78.0));
        let star_rnd = hash21(star_grid);
        if star_rnd > 0.986 {
            let cell = fract(sky_uv * vec2<f32>(110.0 * aspect, 78.0)) - 0.5;
            let twinkle = 0.55 + 0.45 * sin(t * (1.8 + star_rnd * 4.0) + star_rnd * 50.0);
            let s = exp(-dot(cell, cell) * 58.0) * twinkle;
            let fade = 1.0 - smoothstep(0.28, 0.55, sky_uv.y);
            col += vec3<f32>(0.88, 0.92, 1.0) * s * fade * u.astro_and_particles.y * 0.95;
        }
    }

    // Distant mystical mountain silhouettes (two layered ranges, kept soft in mist)
    let m1_uv = uv + px * 0.025;
    let m1_h = 0.48 + 0.065 * sin(m1_uv.x * 4.1 + 0.6) + 0.032 * sin(m1_uv.x * 9.5 + 1.9)
        + (lut_noise(vec2<f32>(m1_uv.x * 1.8, 0.23)) - 0.5) * 0.05;
    if m1_uv.y > m1_h {
        let ridge = smoothstep(m1_h, m1_h + 0.08, m1_uv.y);
        let far_col = mix(u.mist_color.rgb * 0.72, u.shadow_tint.rgb * 1.35, ridge * 0.65);
        col = mix(col, far_col, smoothstep(m1_h - 0.006, m1_h + 0.012, m1_uv.y) * 0.85);
    }

    // Deeper ancient forest ridge + ultra-subtle mysterious spire hint tucked into the mist
    let m2_uv = uv + px * 0.048;
    let pine_jag = (lut_noise(vec2<f32>(m2_uv.x * 12.0, 0.61)) - 0.5) * 0.028;
    let m2_h = 0.55 + 0.052 * sin(m2_uv.x * 3.3 - 0.9) + 0.022 * sin(m2_uv.x * 13.0) + pine_jag;
    if m2_uv.y > m2_h {
        let deep_forest = mix(vec3<f32>(0.045, 0.095, 0.075), u.shadow_tint.rgb, 0.52);
        let fcol = mix(deep_forest, u.mist_color.rgb * 0.62, 0.44);
        col = mix(col, fcol, smoothstep(m2_h - 0.004, m2_h + 0.009, m2_uv.y));
    }

    // Optional faint ancient distant ember light hidden deep in the valley mist (primal mystery)
    let ember_amt = u.parallax_and_cfg.w;
    if ember_amt > 0.01 {
        let epos = vec2<f32>(0.36, 0.545) - px * 0.042;
        var ed = uv - epos;
        ed.x *= aspect;
        let pulse = 0.78 + 0.22 * sin(t * 1.45) * sin(t * 0.63 + 1.2);
        let eglow = exp(-dot(ed, ed) * 340.0) * 0.55 + exp(-dot(ed, ed) * 4200.0) * 1.25;
        col += vec3<f32>(1.0, 0.68, 0.30) * eglow * pulse * ember_amt * (0.28 + 0.72 * night);
    }

    // ------------------------------------------------------------------
    // L1: Flowing valley mist + soft morning/dusk god rays
    // ------------------------------------------------------------------
    let mist_uv = vec2<f32>(uv.x * 1.35 + t * 0.018 * (0.6 + wind * 0.5) + px.x * 0.06, uv.y * 1.9 + 0.25);
    let mist_n = lut_fbm(mist_uv);
    let mist_band = exp(-pow((uv.y - 0.585) / 0.145, 2.0));
    let mist_a = clamp(mist_n * mist_band * u.mist_color.w * 0.92, 0.0, 0.80);
    col = mix(col, u.mist_color.rgb, mist_a);

    // Subtle slanting god rays (morning/afternoon/dusk)
    let ray_str = u.sun_color.w;
    if ray_str > 0.02 {
        let ray_proj = (uv.x - disc_pos.x) * 0.88 - (uv.y - disc_pos.y) * (disc_pos.x - 0.5) * 1.15;
        let rays = pow(max(sin(ray_proj * 26.0 + t * 0.18) * 0.5 + 0.5, 0.0), 4.0)
            * exp(-abs(uv.x - disc_pos.x) * 1.35)
            * (1.0 - smoothstep(0.18, 0.88, uv.y));
        col += u.sun_color.rgb * rays * ray_str * 0.16;
    }

    // ------------------------------------------------------------------
    // L2: Rolling wild flower hills (open, primal, mysterious midground!)
    // ------------------------------------------------------------------
    // Two gentle overlapping meadows; intentionally NO crowded artificial buildings
    let h_back_uv = uv + px * 0.095;
    let hill_back_y = 0.635 + 0.055 * sin(h_back_uv.x * 2.8 + 0.4) - 0.03 * cos(h_back_uv.x * 5.1);
    if h_back_uv.y > hill_back_y {
        let depth = clamp((h_back_uv.y - hill_back_y) / 0.36, 0.0, 1.0);
        let breeze_wave = sin(h_back_uv.x * 9.0 - t * (1.2 + wind * 0.9) + h_back_uv.y * 5.0) * 0.5 + 0.5;
        let grass_n = lut_noise(vec2<f32>(h_back_uv.x * 4.5 + breeze_wave * 0.02, h_back_uv.y * 6.5));
        // Rich varied greens: olive, moss, emerald
        let base_green = mix(vec3<f32>(0.11, 0.24, 0.14), vec3<f32>(0.19, 0.31, 0.15), grass_n);
        let dappled = smoothstep(0.42, 0.78, lut_noise(vec2<f32>(h_back_uv.x * 1.9 + t * 0.012, h_back_uv.y * 2.4)));
        var hcol = base_green * (u.ambient_color.rgb * 1.2 + u.sun_color.rgb * dappled * 0.52);
        hcol = mix(hcol, u.shadow_tint.rgb, (1.0 - dappled) * 0.32);

        // Wind-lit crest highlight + subtle distant meadow blossoms
        let flw_n = lut_noise(vec2<f32>(h_back_uv.x * 16.0 - breeze_wave * 0.03, h_back_uv.y * 22.0));
        let flw_mask = smoothstep(0.68, 0.86, flw_n) * smoothstep(0.02, 0.16, depth);
        let flw_tint = flower_palette(flw_n * 3.7 + floor(h_back_uv.x * 8.0) * 0.13);
        let flw_lit = flw_tint * (u.ambient_color.rgb * 1.1 + u.sun_color.rgb * (0.45 + 0.4 * breeze_wave));
        hcol = mix(hcol, flw_lit, flw_mask * 0.72);

        // Blend crest gracefully into valley mist for mystery
        let crest_mist = (1.0 - smoothstep(0.0, 0.18, depth)) * u.mist_color.w * 0.65;
        hcol = mix(hcol, u.mist_color.rgb, crest_mist);

        let edge = smoothstep(hill_back_y - 0.005, hill_back_y + 0.009, h_back_uv.y);
        col = mix(col, hcol, edge);
    }

    // Secondary closer wild flower hill sweeping softly from right to left
    let h_mid_uv = uv + px * 0.16 + impulse_displace(uv, 0.35);
    let hill_mid_y = 0.735 + 0.068 * cos(h_mid_uv.x * 2.5 - 0.65) + 0.024 * sin(h_mid_uv.x * 6.2);
    if h_mid_uv.y > hill_mid_y {
        let depth = clamp((h_mid_uv.y - hill_mid_y) / 0.28, 0.0, 1.0);
        let wave = sin(h_mid_uv.x * 11.5 - t * (1.55 + wind * 1.15) + h_mid_uv.y * 4.5);
        let sway_x = wave * 0.012 * wind;
        let tex_n = lut_noise(vec2<f32>((h_mid_uv.x + sway_x) * 6.5, h_mid_uv.y * 9.0));
        // Emerald, moss, mint highlights
        let turf = mix(vec3<f32>(0.075, 0.195, 0.115), vec3<f32>(0.16, 0.34, 0.18), tex_n);
        let sun_patch = smoothstep(0.36, 0.76, lut_noise(vec2<f32>(h_mid_uv.x * 1.65 - t * 0.014, h_mid_uv.y * 2.2)));
        var mcol = turf * (u.ambient_color.rgb * 1.15 + u.sun_color.rgb * (0.35 + 0.55 * sun_patch));
        mcol = mix(mcol, u.shadow_tint.rgb, depth * 0.26);

        // Rich sea of mid-ground blooms scattered organically
        let cell_uv = vec2<f32>(h_mid_uv.x + sway_x * 1.4, h_mid_uv.y) * vec2<f32>(18.0 * aspect, 14.0);
        let gid = floor(cell_uv);
        let rnd = hash21(gid);
        if rnd > 0.42 {
            let local = fract(cell_uv) - vec2<f32>(0.5 + (rnd - 0.5) * 0.35, 0.5 + (fract(rnd * 13.7) - 0.5) * 0.35);
            let rad = 0.20 + fract(rnd * 29.3) * 0.22;
            let dot_b = 1.0 - smoothstep(rad * 0.55, rad * 1.05, length(local));
            let bcol = flower_palette(rnd) * (u.ambient_color.rgb * 1.05 + u.sun_color.rgb * (0.48 + 0.25 * wave));
            let sss = u.sun_color.rgb * u.ambient_color.w * 0.14;
            mcol = mix(mcol, bcol + sss, dot_b * 0.9);
        }

        // Soft upper atmospheric rim
        let rim = (1.0 - smoothstep(0.0, 0.08, depth)) * u.mist_color.w * 0.42;
        mcol = mix(mcol, u.mist_color.rgb, rim);
        let edge = smoothstep(hill_mid_y - 0.004, hill_mid_y + 0.008, h_mid_uv.y);
        col = mix(col, mcol, edge);
    }

    // Soft low-lying mist drift across midground to deepen mystery
    let low_mist_n = lut_noise(vec2<f32>(uv.x * 1.8 - t * 0.025, uv.y * 2.2 + 0.6));
    let low_mist_band = exp(-pow((uv.y - 0.72) / 0.10, 2.0));
    col = mix(col, u.mist_color.rgb, low_mist_n * low_mist_band * u.mist_color.w * 0.26);

    // ------------------------------------------------------------------
    // L3: Enveloping foreground floral canopy ("被花花包围" centerpiece!)
    //     Strongest parallax + mouse brush-aside + dew sparkle + SSS glow
    // ------------------------------------------------------------------
    let fg_disp = impulse_displace(uv, 1.0);
    let fg_uv = uv + px * 0.32 + fg_disp;

    // Arching foreground grass & fern foliage framing bottom, left, and right
    var fg_foliage = 0.0;
    let stem_sway = sin(t * (1.6 + wind * 0.95) + fg_uv.x * 6.0) * (0.28 + wind * 0.42);
    for (var i = 0; i < 16; i++) {
        let fi = f32(i);
        let rnd = hash21(vec2<f32>(fi * 3.17, 7.91));
        // Concentrate heavily on left & right flanks, leaving soft viewing valley in center
        var rx = rnd;
        if i < 6 {
            rx = 0.02 + rnd * 0.24;
        } else if i < 12 {
            rx = 0.74 + rnd * 0.24;
        }
        let h = 0.24 + fract(rnd * 9.3) * 0.36;
        let lean = (0.5 - rx) * 0.75 + (fract(rnd * 17.1) - 0.5) * 0.55;
        let w = 0.020 + fract(rnd * 5.7) * 0.020;
        let sw = stem_sway * (0.6 + fract(rnd * 11.1) * 0.7);
        fg_foliage = max(fg_foliage, blade_mask(fg_uv, vec2<f32>(rx, 1.05), h, lean, w, sw));
    }

    if fg_foliage > 0.01 {
        let leaf_grad = clamp((1.05 - fg_uv.y) / 0.55, 0.0, 1.0);
        let leaf_col = mix(vec3<f32>(0.032, 0.088, 0.058), vec3<f32>(0.11, 0.28, 0.14), leaf_grad);
        let leaf_lit = leaf_col * (u.ambient_color.rgb * 1.15 + u.sun_color.rgb * (0.22 + leaf_grad * 0.52))
            + u.sun_color.rgb * u.ambient_color.w * leaf_grad * 0.16;
        col = mix(col, leaf_lit, fg_foliage * 0.94);
    }

    // Hero foreground blossoms wrapping gently around the screen frame (14 crafted layered blooms)
    var blooms = array<vec4<f32>, 14>(
        // Left floral embrace: x, y, radius, seed
        vec4<f32>(0.055, 0.87, 0.095, 0.12),
        vec4<f32>(0.145, 0.91, 0.082, 0.44),
        vec4<f32>(0.035, 0.68, 0.072, 0.71),
        vec4<f32>(0.115, 0.77, 0.068, 0.26),
        vec4<f32>(0.235, 0.95, 0.066, 0.58),
        vec4<f32>(0.078, 0.53, 0.052, 0.88),
        // Bottom sweeping fringe
        vec4<f32>(0.365, 0.985, 0.062, 0.19),
        vec4<f32>(0.640, 0.975, 0.066, 0.79),
        // Right floral embrace
        vec4<f32>(0.945, 0.85, 0.098, 0.53),
        vec4<f32>(0.850, 0.92, 0.080, 0.15),
        vec4<f32>(0.960, 0.66, 0.074, 0.34),
        vec4<f32>(0.885, 0.76, 0.066, 0.64),
        vec4<f32>(0.765, 0.95, 0.065, 0.83),
        vec4<f32>(0.918, 0.51, 0.050, 0.29),
    );

    for (var i = 0; i < 14; i++) {
        let b = blooms[i];
        let phase = b.w * 27.0;
        let sway_o = vec2<f32>(
            sin(t * (1.25 + wind * 0.85) + phase) * 0.011 * (0.45 + wind * 0.65),
            cos(t * (0.95 + wind * 0.55) + phase * 1.3) * 0.005 * (0.45 + wind * 0.65),
        );
        let petals = select(5.0, 6.0, fract(b.w * 5.3) > 0.45);
        let tint = flower_palette(b.w);
        let rot = b.w * 6.283 + sin(t * 0.8 + phase) * 0.06 * wind;
        let b_res = render_blossom(fg_uv, b.xy + sway_o, b.z, petals, rot, tint, light_dir);
        if b_res.a > 0.001 {
            // Blend under current time-of-day mood while preserving flower elegance
            let lit = b_res.rgb * (u.ambient_color.rgb * 1.15 + u.sun_color.rgb * 0.72);
            col = mix(col, lit, b_res.a);
        }
    }

    // Soft top-corner trailing vine hints (very delicate framing without blocking the sky)
    let corner_dist = min(length(vec2<f32>(fg_uv.x * 1.1, fg_uv.y * 1.6)), length(vec2<f32>((1.0 - fg_uv.x) * 1.1, fg_uv.y * 1.6)));
    if corner_dist < 0.34 {
        let vine_n = lut_noise(vec2<f32>(fg_uv.x * 5.5 + stem_sway * 0.04, fg_uv.y * 4.5));
        let vine_a = (1.0 - smoothstep(0.10, 0.34, corner_dist)) * smoothstep(0.45, 0.78, vine_n) * 0.70;
        let vine_col = vec3<f32>(0.045, 0.115, 0.065) * (u.ambient_color.rgb * 1.2 + u.sun_color.rgb * 0.35);
        col = mix(col, vine_col, vine_a);
    }

    // ------------------------------------------------------------------
    // Filmic Color Grade & Soft Vignette
    // ------------------------------------------------------------------
    let vign_p = uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.42, 0.96, length(vign_p * vec2<f32>(1.08, 1.0))) * 0.34;
    col *= vign * u.sky_horizon.w;
    col = tone_map_aces(col);

    // Palette values are authored in perceptual sRGB; convert to linear for the sRGB surface
    // so night stays rich deep indigo, dusk stays dramatic rose-gold, and greens stay velvety.
    let linear_col = pow(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    return vec4<f32>(linear_col, 1.0);
}
