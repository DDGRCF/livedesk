// Independent Botanical Entity Sprite Shader (True Scene Graph Layering!)
// Each flower cluster, peony, poppy clump, fern frond, and hanging ivy vine is rendered
// as its OWN transformed mesh pivoted at its stem/root anchor, seamlessly lit by the exact
// same 5-period ACES cinema relighting curve as the unobstructed background!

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
    sky_event: vec4<f32>,
    impulses: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> u: SceneUniform;
@group(0) @binding(1) var noise_tex: texture_2d<f32>;
@group(0) @binding(2) var noise_samp: sampler;
@group(0) @binding(3) var sprite_tex: texture_2d_array<f32>;

struct VsIn {
    @builtin(vertex_index) vid: u32,
    @location(0) pos_size: vec4<f32>,        // xy=anchor UV, zw=w_uv, h_uv
    @location(1) anchor_rot_flip: vec4<f32>, // xy=pivot UV, z=angle, w=flip_x
    @location(2) params: vec4<f32>,          // x=layer, y=depth, z=shimmer, w=warmth
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) screen_uv: vec2<f32>,
    @location(2) @interpolate(flat) layer: i32,
    @location(3) depth: f32,
    @location(4) shimmer: f32,
    @location(5) warmth: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    // Two-triangle unit quad covering UV 0..1
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let q = corners[in.vid];
    let aspect = u.time_and_wind.z;
    let pivot = in.anchor_rot_flip.xy;
    let angle = in.anchor_rot_flip.z;
    let flip = in.anchor_rot_flip.w;

    // Local offset from pivot in aspect-corrected units so rotation never skews petals!
    var local = (q - pivot) * in.pos_size.zw;
    local.x *= flip;
    let metric = vec2<f32>(local.x * aspect, local.y);
    let c = cos(angle);
    let s = sin(angle);
    let rot_m = vec2<f32>(metric.x * c - metric.y * s, metric.x * s + metric.y * c);
    let screen_uv = in.pos_size.xy + vec2<f32>(rot_m.x / aspect, rot_m.y);

    var out: VsOut;
    out.pos = vec4<f32>(screen_uv.x * 2.0 - 1.0, 1.0 - screen_uv.y * 2.0, 0.0, 1.0);
    out.uv = q;
    out.screen_uv = screen_uv;
    out.layer = i32(round(in.params.x));
    out.depth = in.params.y;
    out.shimmer = in.params.z;
    out.warmth = in.params.w;
    return out;
}

fn srgb_to_lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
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
    let samp = textureSample(sprite_tex, noise_samp, in.uv, in.layer);
    // Crisp alpha tighten eliminates any faint white studio rim on tiny ivy/fern leaflets!
    let clean_a = smoothstep(0.20, 0.72, samp.a);
    if clean_a < 0.02 {
        discard;
    }

    let night = u.time_and_wind.w;
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);

    // Studio-lit botanical cutouts are ~1.8x brighter than real outdoor shadow foliage;
    // bring them into true theatrical exposure so they sit INSIDE the film frame instead of floating!
    let exposure_match = mix(0.46, 0.34, night);
    var raw = samp.rgb * exposure_match * vec3<f32>(1.0 + in.warmth, 1.0, 1.0 - in.warmth);
    // Slight contrast deepen so velvet crimson roses & emerald leaves feel lush, not pastel!
    raw = pow(max(raw, vec3<f32>(0.0)), vec3<f32>(1.18));

    let lum = dot(raw, vec3<f32>(0.2126, 0.7152, 0.0722));
    let max_c = max(raw.r, max(raw.g, raw.b));
    let min_c = min(raw.r, min(raw.g, raw.b));
    let sat = select(0.0, (max_c - min_c) / max_c, max_c > 0.001);
    let petal_like = smoothstep(0.10, 0.45, sat) * smoothstep(0.04, 0.28, raw.r - raw.g * 0.85)
        + smoothstep(0.20, 0.55, lum) * 0.5;

    // Exact same split-tone cinema grading as unobstructed bg_clean shader!
    let golden_factor = clamp((u.sun_color.w - 0.50) * 2.1, 0.0, 1.0) * (1.0 - smoothstep(0.50, 0.90, night));
    let dawn_cool = smoothstep(0.65, 0.95, u.shadow_tint.w) * (1.0 - night);
    let shadow_w = 1.0 - smoothstep(0.03, 0.28, lum);
    let high_w = smoothstep(0.14, 0.56, lum);

    let shadow_grade = mix(
        mix(vec3<f32>(0.58, 0.76, 0.86), shd_l * 1.85 + vec3<f32>(0.015, 0.02, 0.04), 0.74),
        vec3<f32>(0.032, 0.056, 0.145),
        night,
    );
    let high_grade = mix(
        mix(vec3<f32>(0.92, 0.98, 1.02), sun_l * 1.48 + vec3<f32>(0.12), 0.78),
        vec3<f32>(0.22, 0.34, 0.58),
        night,
    );

    var col = raw * mix(shadow_grade, high_grade, smoothstep(0.03, 0.44, lum));
    col = mix(col, col * vec3<f32>(0.84, 0.94, 1.18), dawn_cool * shadow_w * 0.52);
    col = mix(col, col * (vec3<f32>(1.20, 0.62, 0.52) + sun_l * 0.68), golden_factor * (0.36 + 0.38 * high_w) * (1.0 - dawn_cool * 0.72));

    // Grounded contact shadow: darken lower roots/outer corners softly so flowers emerge organically
    // out of the shadowed forest floor rather than looking pasted on top!
    let root_ao = mix(0.46, 1.0, smoothstep(1.02, 0.68, in.screen_uv.y));
    let top_ao = mix(0.55, 1.0, smoothstep(-0.02, 0.28, in.screen_uv.y));
    col *= mix(1.0, root_ao, select(1.0, 0.0, in.screen_uv.y < 0.45));
    col *= mix(1.0, top_ao, select(0.0, 1.0, in.screen_uv.y < 0.45));

    // Gentle aerial mist blend for slightly deeper midground entities
    let haze = (1.0 - in.depth) * u.mist_color.w * 0.26;
    col = mix(col, mist_l, haze);

    // Subtle moonlight silver rim on petals at night
    if night > 0.05 {
        col += raw * vec3<f32>(0.22, 0.30, 0.52) * clamp(petal_like, 0.0, 1.0) * night * 0.48;
    }

    // Backlight SSS translucency at dusk / dawn
    col += raw * sun_l * clamp(petal_like, 0.0, 1.0) * u.ambient_color.w * (0.20 + 0.32 * golden_factor) * (1.0 - night * 0.75);

    // Tactile luminous dew shimmer on THIS SPECIFIC entity when brushed/clicked!
    if in.shimmer > 0.02 {
        let rim = smoothstep(0.2, 0.95, 1.0 - abs(clean_a - 0.55) * 2.0);
        let boost = (0.30 + 0.48 * rim + 0.35 * clamp(petal_like, 0.0, 1.0)) * in.shimmer;
        let s_col = mix(sun_l, srgb_to_lin(vec3<f32>(1.0, 0.88, 0.62)), night);
        col += (raw * 0.55 + s_col * 0.26) * boost * mix(0.55, 0.85, night);
    }

    // Match background vignette & ACES Filmic curve
    let vp = in.screen_uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.38, 0.96, length(vp * vec2<f32>(1.06, 1.0))) * mix(0.28, 0.44, night);
    col = tone_map_aces(max(col, vec3<f32>(0.0)) * vign * mix(1.32, 1.38, night) * u.sky_horizon.w);
    return vec4<f32>(col, clean_a);
}
