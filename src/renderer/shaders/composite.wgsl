// Unified Single-Pass Cinema Post-Process (Linear HDR -> Optical Halation + Vignette + ACES)
// Runs ONCE after ALL layers (background, flow clouds/mist, distant actors, foreground entities,
// and particles) have composited together in true linear HDR space!
// Eliminates double-ACES muddy edges and binds every layer into one cohesive film lens.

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
@group(0) @binding(1) var hdr_tex: texture_2d<f32>;
@group(0) @binding(2) var hdr_samp: sampler;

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

fn tone_map_aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn bright_extract(c: vec3<f32>) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let k = smoothstep(0.75, 1.85, l);
    return c * k;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let night = u.time_and_wind.w;
    let quality = u.parallax_and_cfg.z;

    var col = textureSampleLevel(hdr_tex, hdr_samp, uv, 0.0).rgb;

    // Lightweight single-pass optical lens halation / soft bloom on HDR highlights (> 0.75)
    // Naturally bleeds moonlight, sunbeams, castle windows & fireflies softly across nearby vines!
    if quality >= 0.5 {
        let dims = vec2<f32>(textureDimensions(hdr_tex));
        let px = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
        let r1 = px * 4.5;
        let r2 = px * 11.0;
        var bloom = vec3<f32>(0.0);
        bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(r1.x, r1.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
        bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(-r1.x, r1.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
        bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(r1.x, -r1.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
        bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(-r1.x, -r1.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
        if quality >= 1.5 {
            bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(r2.x, 0.0), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb) * 0.65;
            bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(-r2.x, 0.0), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb) * 0.65;
            bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(0.0, r2.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb) * 0.65;
            bloom += bright_extract(textureSampleLevel(hdr_tex, hdr_samp, clamp(uv + vec2<f32>(0.0, -r2.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb) * 0.65;
            bloom /= 6.6;
        } else {
            bloom /= 4.0;
        }
        col += bloom * mix(0.24, 0.42, night);
    }

    // ONE unified subtle cinema vignette across the entire composited scene
    let vp = uv - vec2<f32>(0.5, 0.48);
    let vign = 1.0 - smoothstep(0.42, 0.98, length(vp * vec2<f32>(1.06, 1.0))) * mix(0.22, 0.36, night);

    // ONE unified exposure + ACES Filmic tone map (hardware sRGB target encodes linear -> sRGB cleanly!)
    let mapped = tone_map_aces(max(col, vec3<f32>(0.0)) * vign * mix(1.36, 1.42, night) * u.sky_horizon.w);
    return vec4<f32>(mapped, 1.0);
}
