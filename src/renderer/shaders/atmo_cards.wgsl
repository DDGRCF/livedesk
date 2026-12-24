// Ultra-Subtle Terrain-Aware Linear HDR Atmospheric Wisps (ZERO horizontal bars, ZERO double-ACES!)
// Adds gentle drifting parallax filaments ONLY inside the open upper sky and the misty valley
// basin (angled gently along the mountain slopes so nothing ever looks like a horizontal strip!).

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
    cursor_and_state: vec4<f32>,
    shooting_star: vec4<f32>,
    sky_event: vec4<f32>,
    impulses: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> u: SceneUniform;
@group(0) @binding(1) var atmo_tex: texture_2d_array<f32>;
@group(0) @binding(2) var atmo_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) screen_uv: vec2<f32>,
    @location(2) @interpolate(flat) layer: i32,
    @location(3) opacity: f32,
};

struct CardSpec {
    base_x: f32,
    base_y: f32,
    w: f32,
    h: f32,
    rot: f32,
    speed: f32,
    parallax: f32,
    opacity: f32,
    layer: i32,
    flip_x: f32,
};

fn get_card(i: u32) -> CardSpec {
    // 3 ultra-soft high sky wisps + 3 gently tilted gorge wisps (NO parallel horizontal bars!)
    switch i {
        case 0u: { return CardSpec(0.22, 0.12, 0.74, 0.30,  0.03, 0.022, 0.020, 0.28, 0,  1.0); }
        case 1u: { return CardSpec(0.76, 0.15, 0.68, 0.28, -0.04, 0.030, 0.026, 0.24, 0, -1.0); }
        case 2u: { return CardSpec(0.48, 0.07, 0.82, 0.28,  0.02, 0.016, 0.015, 0.22, 0,  1.0); }
        // Gorge mist wisps tilted gently along the valley V-basin (~0.45..0.55)
        case 3u: { return CardSpec(0.28, 0.48, 0.56, 0.26,  0.14, 0.028, 0.024, 0.24, 1,  1.0); }
        case 4u: { return CardSpec(0.68, 0.49, 0.58, 0.26, -0.15, 0.034, 0.030, 0.24, 1, -1.0); }
        default: { return CardSpec(0.50, 0.54, 0.54, 0.24,  0.05, 0.042, 0.038, 0.20, 1,  1.0); }
    }
}

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let q = corners[vid];
    let c = get_card(iid);
    let t = u.time_and_wind.x;
    let wind = u.time_and_wind.y;
    let aspect = u.time_and_wind.z;
    let px = u.parallax_and_cfg.xy;

    let span = 1.90;
    let drift = fract((c.base_x + t * c.speed * (0.72 + wind * 0.65) + 0.45) / span) * span - 0.45;
    let bob_y = sin(t * 0.25 + f32(iid) * 2.1) * 0.008;
    let center = vec2<f32>(drift + px.x * c.parallax, c.base_y + bob_y + px.y * c.parallax * 0.6);
    let wrap_fade = smoothstep(-0.44, 0.02, drift) * (1.0 - smoothstep(0.98, 1.44, drift));

    let local = (q - vec2<f32>(0.5)) * vec2<f32>(c.w * aspect, c.h);
    let cs = cos(c.rot);
    let sn = sin(c.rot);
    let r = vec2<f32>(local.x * cs - local.y * sn, local.x * sn + local.y * cs);
    let screen_uv = center + vec2<f32>(r.x / aspect, r.y);

    var out: VsOut;
    out.pos = vec4<f32>(screen_uv.x * 2.0 - 1.0, 1.0 - screen_uv.y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(select(1.0 - q.x, q.x, c.flip_x > 0.0), q.y);
    out.screen_uv = screen_uv;
    out.layer = c.layer;
    out.opacity = c.opacity * wrap_fade;
    return out;
}

fn srgb_to_lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if in.opacity <= 0.004 {
        discard;
    }
    let aspect = u.time_and_wind.z;
    let cur = u.cursor_and_state.xy;
    let pointer_energy = u.cursor_and_state.w;

    var cd = in.screen_uv - cur;
    cd.x *= aspect;
    let cdist = length(cd);
    let push_amt = smoothstep(0.24, 0.02, cdist) * pointer_energy;
    var uv = in.uv;
    if cdist > 0.002 && push_amt > 0.005 {
        uv -= normalize(cd) * vec2<f32>(0.05 / aspect, 0.04) * push_amt;
    }

    let samp = textureSample(atmo_tex, atmo_samp, clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998)), in.layer);
    // Keep gorge mist strictly nestled inside the center valley basin (fades out cleanly before dark edge ridges!)
    var basin_mask = 1.0;
    if in.layer == 1 {
        let horiz = smoothstep(0.06, 0.28, in.screen_uv.x) * (1.0 - smoothstep(0.72, 0.94, in.screen_uv.x));
        let vert = smoothstep(0.36, 0.46, in.screen_uv.y) * (1.0 - smoothstep(0.56, 0.66, in.screen_uv.y));
        basin_mask = horiz * vert;
    } else {
        basin_mask = 1.0 - smoothstep(0.26, 0.40, in.screen_uv.y);
    }

    let a = samp.a * in.opacity * basin_mask * (1.0 - push_amt * 0.60);
    if a <= 0.003 {
        discard;
    }

    let night = u.time_and_wind.w;
    let sky_top_l = srgb_to_lin(u.sky_top.rgb);
    let sky_hor_l = srgb_to_lin(u.sky_horizon.rgb);
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);
    let golden_factor = clamp((u.sun_color.w - 0.50) * 2.1, 0.0, 1.0) * (1.0 - smoothstep(0.50, 0.90, night));

    var col: vec3<f32>;
    if in.layer == 0 {
        let crest = clamp((1.0 - in.uv.y) * 0.55 + samp.r * 0.65 - 0.18, 0.0, 1.0);
        let dark_c = mix(shd_l * 1.3 + sky_top_l * 0.45, sky_top_l * 0.82, night);
        let bright_c = mix(
            mix(sky_hor_l * 1.12, sun_l * 1.48, 0.42 + golden_factor * 0.35),
            sky_hor_l * 1.10 + vec3<f32>(0.06, 0.10, 0.18),
            night,
        );
        col = mix(dark_c, bright_c, crest);
    } else {
        let mist_tint = mix(
            mix(mist_l * 1.05, sun_l * 1.12, 0.28 + golden_factor * 0.25),
            mix(mist_l * 1.08, vec3<f32>(0.16, 0.24, 0.42), 0.42),
            night,
        );
        col = mist_tint * (0.72 + 0.45 * samp.r);
    }

    // Pure LINEAR HDR output — NO ACES here!
    return vec4<f32>(max(col, vec3<f32>(0.0)), clamp(a, 0.0, 0.42));
}
