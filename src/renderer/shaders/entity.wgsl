// Independent Botanical Entity Sprite Shader — Pure Linear HDR + Unified Directional Lighting!
// Key fixes over v1:
//   - Outputs pure LINEAR HDR radiance (NO per-layer ACES or vignette! Composite pass runs ONCE!)
//   - REMOVED grey distant haze from foreground flowers (fixes washed-out cardboard cutout look!)
//   - Added genuine directional sunlight gradient (`light_dir`) across every blossom cluster so
//     sunward faces glow warm & shadowed faces catch cool sky bounce matching the background valley!
//   - Added warm golden backlit rim glow on upper hanging ivy vines & petals against bright sky!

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

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let samp = textureSample(sprite_tex, noise_samp, in.uv, in.layer);
    let clean_a = smoothstep(0.18, 0.70, samp.a);
    if clean_a < 0.02 {
        discard;
    }

    let night = u.time_and_wind.w;
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let shd_l = srgb_to_lin(u.shadow_tint.rgb);
    let sky_hor_l = srgb_to_lin(u.sky_horizon.rgb);
    let light_dir = u.light_and_disc.xy;

    // Normalize studio-lit botanical cutout into natural outdoor albedo matching `bg_clean.jpg`
    let exposure_match = mix(0.44, 0.34, night);
    var raw = samp.rgb * exposure_match * vec3<f32>(1.0 + in.warmth, 1.0, 1.0 - in.warmth);
    raw = pow(max(raw, vec3<f32>(0.0)), vec3<f32>(1.14));

    let lum = dot(raw, vec3<f32>(0.2126, 0.7152, 0.0722));
    let max_c = max(raw.r, max(raw.g, raw.b));
    let min_c = min(raw.r, min(raw.g, raw.b));
    let sat = select(0.0, (max_c - min_c) / max_c, max_c > 0.001);
    let petal_like = clamp(
        smoothstep(0.10, 0.45, sat) * smoothstep(0.03, 0.25, raw.r - raw.g * 0.85)
            + smoothstep(0.18, 0.50, lum) * 0.45,
        0.0,
        1.0,
    );

    // Real directional lighting across each botanical cluster matching the scene's sun/moon vector!
    // Center-outward sprite normal approximates volumetric spherical blossom mass:
    let sp_vec = vec2<f32>((in.uv.x - 0.5) * 2.0, (0.5 - in.uv.y) * 2.0);
    let dir_lit = clamp(dot(sp_vec, normalize(light_dir + vec2<f32>(0.25, 0.45))) * 0.5 + 0.55, 0.22, 1.18);
    // Slight inward-facing light catching the open sunlit valley in the center of the screen:
    let valley_facing = smoothstep(0.55, 0.10, abs(in.screen_uv.x - 0.5)) * 0.28 + 0.72;

    // Exact same split-tone cinema curve as `bg_clean.wgsl` (ZERO distant grey fog on near flowers!)
    let golden_factor = clamp((u.sun_color.w - 0.50) * 2.1, 0.0, 1.0) * (1.0 - smoothstep(0.50, 0.90, night));
    let dawn_cool = smoothstep(0.65, 0.95, u.shadow_tint.w) * (1.0 - night);
    let shadow_w = 1.0 - smoothstep(0.03, 0.28, lum);
    let high_w = smoothstep(0.14, 0.54, lum);

    let shadow_grade = mix(
        mix(vec3<f32>(0.58, 0.76, 0.94), shd_l * 1.85 + vec3<f32>(0.025, 0.03, 0.065), 0.70),
        vec3<f32>(0.044, 0.068, 0.175),
        night,
    );
    let high_grade = mix(
        mix(vec3<f32>(0.98, 1.02, 1.08), sun_l * 1.48 + vec3<f32>(0.14), 0.72),
        vec3<f32>(0.28, 0.36, 0.66),
        night,
    );

    var col = raw * mix(shadow_grade, high_grade, smoothstep(0.03, 0.44, lum)) * dir_lit * valley_facing;
    col = mix(col, col * vec3<f32>(0.86, 0.94, 1.18), dawn_cool * shadow_w * 0.46);
    // Romantic rose-pink & lavender twilight instead of muddy brown-yellow!
    col = mix(col, col * (vec3<f32>(1.06, 0.78, 0.96) + sun_l * 0.54), golden_factor * (0.30 + 0.32 * high_w) * (1.0 - dawn_cool * 0.68));

    // Warm golden sky rim-light on upper hanging ivy vines & leaf edges (prevents black cutout look!)
    let edge_rim = smoothstep(0.92, 0.30, clean_a);
    if in.layer == 4 {
        let sky_wrap = mix(sky_hor_l * 0.55 + sun_l * 0.65, vec3<f32>(0.16, 0.24, 0.44), night);
        col += sky_wrap * (edge_rim * 0.65 + (1.0 - in.uv.y) * 0.10) * mix(0.65, 0.38, night);
    }

    // Natural ground contact shadow ONLY right at the very bottom soil edge
    let root_ao = mix(0.52, 1.0, smoothstep(1.02, 0.76, in.screen_uv.y));
    col *= select(root_ao, 1.0, in.layer == 4);

    // Subtle moonlight silver rim on petals at night
    if night > 0.05 {
        col += raw * vec3<f32>(0.24, 0.34, 0.58) * petal_like * night * 0.52;
    }

    // Warm petal backlight SSS translucency at dawn & dusk
    col += raw * sun_l * petal_like * u.ambient_color.w * (0.24 + 0.38 * golden_factor) * (1.0 - night * 0.75);

    // Tactile luminous HDR dew shimmer on THIS SPECIFIC entity when brushed/clicked!
    if in.shimmer > 0.02 {
        let boost = (0.32 + 0.55 * edge_rim + 0.35 * petal_like) * in.shimmer;
        let s_col = mix(sun_l, srgb_to_lin(vec3<f32>(1.0, 0.88, 0.62)), night);
        col += (raw * 0.50 + s_col * 0.32) * boost * mix(0.55, 0.90, night);
    }

    // Pure LINEAR HDR output — NO ACES / NO vignette here!
    return vec4<f32>(max(col, vec3<f32>(0.0)), clean_a);
}
