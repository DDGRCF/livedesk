// Cinema VFX Atmospheric Cards Shader (Real Photographic Wispy Clouds & Silky Alpine Valley Mist!)
// Rendered cleanly after `bg_clean` and BEFORE distant birds/foreground roses:
//   - Layer 0: `cloud_bank.png` (4 independent drifting sky cloud banks with sunward top / cool base)
//   - Layer 1: `valley_mist.png` (6 independent drifting silky valley mist ribbons curling through pines)
// Zero Perlin-noise mud! Gently parts when cursor sweeps across clouds or fog!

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
    speed: f32,
    parallax: f32,
    opacity: f32,
    layer: i32,
    flip_x: f32,
};

fn get_card(i: u32) -> CardSpec {
    // 4 independent sky cloud banks (layer 0) + 6 silky alpine mist ribbons (layer 1)
    switch i {
        case 0u: { return CardSpec(0.18, 0.11, 0.72, 0.34, 0.024, 0.022, 0.56, 0,  1.0); }
        case 1u: { return CardSpec(0.68, 0.16, 0.66, 0.30, 0.032, 0.028, 0.50, 0, -1.0); }
        case 2u: { return CardSpec(0.42, 0.07, 0.80, 0.32, 0.018, 0.018, 0.44, 0,  1.0); }
        case 3u: { return CardSpec(0.95, 0.21, 0.58, 0.26, 0.038, 0.034, 0.46, 0, -1.0); }
        case 4u: { return CardSpec(0.15, 0.45, 0.78, 0.24, 0.026, 0.026, 0.58, 1,  1.0); }
        case 5u: { return CardSpec(0.65, 0.48, 0.82, 0.25, 0.032, 0.032, 0.54, 1, -1.0); }
        case 6u: { return CardSpec(0.38, 0.54, 0.74, 0.22, 0.044, 0.042, 0.56, 1,  1.0); }
        case 7u: { return CardSpec(0.88, 0.56, 0.76, 0.23, 0.050, 0.048, 0.52, 1, -1.0); }
        case 8u: { return CardSpec(0.24, 0.61, 0.68, 0.20, 0.058, 0.058, 0.42, 1, -1.0); }
        default: { return CardSpec(0.76, 0.63, 0.64, 0.19, 0.064, 0.064, 0.38, 1,  1.0); }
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
    let px = u.parallax_and_cfg.xy;

    // Seamless horizontal wrap across [-0.45, 1.45] with smooth fade at wrap extremes!
    let span = 1.90;
    let drift = fract((c.base_x + t * c.speed * (0.72 + wind * 0.65) + 0.45) / span) * span - 0.45;
    let bob_y = sin(t * 0.28 + f32(iid) * 1.9) * 0.008;
    let center = vec2<f32>(drift + px.x * c.parallax, c.base_y + bob_y + px.y * c.parallax * 0.6);

    // Fade gently when entering/leaving off-screen wrap boundaries (zero pop-in!)
    let wrap_fade = smoothstep(-0.44, -0.05, drift) * (1.0 - smoothstep(1.05, 1.44, drift));
    let screen_uv = center + (q - vec2<f32>(0.5)) * vec2<f32>(c.w, c.h);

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

fn tone_map_aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if in.opacity <= 0.004 {
        discard;
    }

    let aspect = u.time_and_wind.z;
    let cur = u.cursor_and_state.xy;
    let pointer_energy = u.cursor_and_state.w;

    // Gentle local parting when cursor glides through a cloud or mist ribbon!
    var cd = in.screen_uv - cur;
    cd.x *= aspect;
    let cdist = length(cd);
    let push_amt = smoothstep(0.24, 0.02, cdist) * pointer_energy;
    var uv = in.uv;
    if cdist > 0.002 && push_amt > 0.005 {
        uv -= normalize(cd) * vec2<f32>(0.06 / aspect, 0.05) * push_amt;
    }

    let samp = textureSample(atmo_tex, atmo_samp, clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998)), in.layer);
    let part_fade = 1.0 - push_amt * 0.58;
    let base_a = samp.a * in.opacity * part_fade;
    if base_a <= 0.004 {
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
    var final_a: f32;

    if in.layer == 0 {
        // Real photographic cloud deck: sunlit crest on top/bright wisps, cool shadowed underside!
        let crest = clamp((1.0 - in.uv.y) * 0.55 + samp.r * 0.65 - 0.18, 0.0, 1.0);
        let dark_c = mix(shd_l * 1.4 + sky_top_l * 0.45, sky_top_l * 0.85, night);
        let bright_c = mix(
            mix(sky_hor_l * 1.20, sun_l * 1.55, 0.40 + golden_factor * 0.40),
            sky_hor_l * 1.15 + vec3<f32>(0.08, 0.12, 0.22),
            night,
        );
        col = mix(dark_c, bright_c, crest);
        final_a = base_a * mix(0.88, 0.78, night);
    } else {
        // Silky translucent alpine valley mist: luminous pearl-gold in daylight, ethereal silver-blue at night!
        let mist_tint = mix(
            mix(mist_l * 1.12, sun_l * 1.18, 0.28 + golden_factor * 0.25),
            mix(mist_l * 1.15, vec3<f32>(0.18, 0.26, 0.44), 0.42),
            night,
        );
        col = mist_tint * (0.72 + 0.48 * samp.r);
        final_a = base_a * clamp(u.mist_color.w * 0.92, 0.25, 0.82);
    }

    let vp = in.screen_uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.42, 0.98, length(vp * vec2<f32>(1.06, 1.0))) * mix(0.22, 0.36, night);
    col = tone_map_aces(max(col, vec3<f32>(0.0)) * vign * mix(1.22, 1.28, night) * u.sky_horizon.w);
    return vec4<f32>(col, clamp(final_a, 0.0, 0.78));
}
