// Stateless GPU-Instanced Particles: Flower Petals (day/dusk) + Fireflies (dusk/night)
// Zero CPU particle loop per frame — single `draw(0..6, 0..N)` call!

struct SceneUniform {
    time_and_wind: vec4<f32>,       // x=time, y=wind, z=aspect, w=night_factor
    parallax_and_cfg: vec4<f32>,    // x=px, y=py, z=quality(0/1/2), w=distant_ember
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_color: vec4<f32>,
    shadow_tint: vec4<f32>,
    mist_color: vec4<f32>,
    light_and_disc: vec4<f32>,
    astro_and_particles: vec4<f32>, // x=moon, y=star, z=firefly, w=petal
    impulses: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> u: SceneUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) alpha: f32,
    @location(3) kind: f32, // 0.0 = petal, 1.0 = firefly
};

fn hash11(p: f32) -> f32 {
    return fract(sin(p * 127.1 + 311.7) * 43758.5453123);
}

fn petal_color(id: f32) -> vec3<f32> {
    let t = fract(id * 9.17);
    if t < 0.24 {
        return vec3<f32>(0.98, 0.95, 0.89); // 奶油白
    } else if t < 0.48 {
        return vec3<f32>(0.96, 0.74, 0.80); // 柔粉
    } else if t < 0.68 {
        return vec3<f32>(0.88, 0.48, 0.58); // 玫瑰
    } else if t < 0.85 {
        return vec3<f32>(0.82, 0.74, 0.95); // 薰衣草紫
    }
    return vec3<f32>(0.97, 0.90, 0.58); // 鹅黄
}

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = quad[vid];
    let fi = f32(iid);
    let seed_a = hash11(fi * 1.13 + 0.5);
    let seed_b = hash11(fi * 2.47 + 3.1);
    let seed_c = hash11(fi * 4.31 + 7.4);

    let t = u.time_and_wind.x;
    let wind = u.time_and_wind.y;
    let aspect = u.time_and_wind.z;
    let px = u.parallax_and_cfg.xy;

    // Last ~35% of instances act as fireflies at dusk/night
    let is_firefly = (iid % 3u) == 0u;
    var uv: vec2<f32>;
    var size: f32;
    var col: vec3<f32>;
    var alpha: f32;
    var rot: f32;

    if is_firefly {
        let base_x = fract(seed_a + sin(t * (0.14 + seed_c * 0.12) + seed_b * 6.28) * 0.08 + t * 0.008 * (seed_c - 0.5));
        let base_y = 0.42 + seed_b * 0.50 + cos(t * (0.28 + seed_a * 0.22) + seed_c * 6.28) * 0.04;
        uv = vec2<f32>(base_x, base_y) + px * (0.12 + seed_c * 0.22);
        let pulse = pow(max(sin(t * (1.2 + seed_a * 1.9) + seed_b * 18.0) * 0.5 + 0.5, 0.0), 2.5);
        size = 0.014 + seed_c * 0.016;
        col = mix(vec3<f32>(1.0, 0.80, 0.36), vec3<f32>(0.84, 0.96, 0.52), seed_a * 0.35);
        alpha = u.astro_and_particles.z * pulse * (0.45 + seed_c * 0.55);
        rot = 0.0;
    } else {
        // Gently drifting curved petals swept across the hill by the breeze
        let fall_speed = 0.036 + seed_b * 0.040;
        let drift_speed = (0.045 + seed_a * 0.045) * (0.55 + wind * 0.72);
        let x = fract(seed_a + t * drift_speed + sin(t * (0.9 + seed_c) + seed_b * 12.0) * 0.028);
        let y = fract(seed_b + t * fall_speed);
        uv = vec2<f32>(x, y) + px * (0.15 + seed_c * 0.24);
        size = 0.009 + seed_c * 0.013;
        col = petal_color(seed_a + seed_b) * (u.ambient_color.rgb * 0.95 + u.sun_color.rgb * 0.75);
        // Fade softly near screen wrap edges
        let edge_fade = smoothstep(0.0, 0.08, y) * (1.0 - smoothstep(0.90, 1.0, y));
        alpha = u.astro_and_particles.w * edge_fade * (0.55 + seed_c * 0.42);
        rot = t * (1.4 + seed_c * 2.2) + seed_a * 6.283;
    }

    // Mouse breeze impulse deflects nearby petals and fireflies gracefully
    for (var i = 0; i < 8; i++) {
        let imp = u.impulses[i];
        if imp.z > 0.01 {
            var d = uv - imp.xy;
            d.x *= aspect;
            let dist = length(d);
            let influence = imp.z * exp(-pow((dist - imp.w * 0.45) / (0.12 + imp.w * 0.25), 2.0));
            if dist > 0.001 {
                uv += vec2<f32>(d.x / aspect, d.y) / dist * influence * 0.065;
            }
        }
    }

    let c = cos(rot);
    let s = sin(rot);
    let rotated = vec2<f32>(corner.x * c - corner.y * s, corner.x * s + corner.y * c);
    let offset = vec2<f32>(rotated.x / aspect, rotated.y) * size;
    let final_uv = uv + offset;

    var out: VsOut;
    out.pos = vec4<f32>(final_uv.x * 2.0 - 1.0, 1.0 - final_uv.y * 2.0, 0.0, 1.0);
    out.local = corner;
    out.color = col;
    out.alpha = alpha;
    out.kind = select(0.0, 1.0, is_firefly);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if in.alpha <= 0.004 {
        discard;
    }

    // Convert perceptual particle tint to linear to match sRGB render target.
    let lin_col = pow(clamp(in.color, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    if in.kind > 0.5 {
        // Soft glowing firefly orb with warm bright core
        let d = length(in.local);
        let core = exp(-d * d * 9.5);
        let halo = exp(-d * d * 2.6) * 0.48;
        let a = (core + halo) * in.alpha;
        if a <= 0.003 {
            discard;
        }
        return vec4<f32>(lin_col * (0.95 + core * 1.4), a);
    }

    // Softly sculpted elliptical flower petal
    let p = vec2<f32>(in.local.x * 0.95, in.local.y * 1.48);
    let d = length(p);
    let shape = 1.0 - smoothstep(0.68, 1.0, d);
    if shape <= 0.005 {
        discard;
    }
    return vec4<f32>(lin_col, shape * in.alpha);
}
