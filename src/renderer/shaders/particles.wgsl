// Stateless GPU-Instanced Particles: Sculpted Tumbling Petals + Silky-Round Fireflies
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
    cursor_and_state: vec4<f32>,    // xy=cursor_uv, z=castle_glow, w=pointer_energy
    shooting_star: vec4<f32>,       // xy=origin, z=progress(0..1), w=active
    sky_event: vec4<f32>,
    impulses: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> u: SceneUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) alpha: f32,
    @location(3) kind: f32,  // 0.0 = petal, 1.0 = firefly
    @location(4) phase: f32, // tumble/flicker variation
};

fn hash11(p: f32) -> f32 {
    return fract(sin(p * 127.1 + 311.7) * 43758.5453123);
}

fn petal_color(id: f32) -> vec3<f32> {
    let t = fract(id * 9.17);
    if t < 0.25 {
        return vec3<f32>(0.98, 0.94, 0.87); // 奶油白
    } else if t < 0.49 {
        return vec3<f32>(0.96, 0.72, 0.78); // 柔粉
    } else if t < 0.69 {
        return vec3<f32>(0.85, 0.44, 0.54); // 玫瑰
    } else if t < 0.85 {
        return vec3<f32>(0.80, 0.72, 0.94); // 薰衣草紫
    }
    return vec3<f32>(0.97, 0.89, 0.56); // 鹅黄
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

    // ~36% of instances become delicate, poetic fireflies at dusk & night
    let is_firefly = (iid % 8u) < 3u;
    var uv: vec2<f32>;
    var size: f32;
    var col: vec3<f32>;
    var alpha: f32;
    var rot: f32;
    var tumble = 1.0;

    if is_firefly {
        // Keep firefly count restrained & poetic: hide ~30% and vary sizes for genuine depth-of-field
        let keep = select(1.0, 0.0, seed_b < 0.30);
        let base_x = fract(
            seed_a * 0.90 + 0.05
            + sin(t * (0.14 + seed_c * 0.14) + seed_b * 6.283) * 0.048
            + t * 0.005 * (seed_c - 0.5)
        );
        // Hover mostly inside the valley & lower flanking vines (avoid peppering the sky)
        let base_y = 0.48 + seed_b * 0.46 + cos(t * (0.24 + seed_a * 0.22) + seed_c * 6.283) * 0.028;
        uv = vec2<f32>(base_x, base_y) + px * (0.12 + seed_c * 0.28);
        let pulse = pow(max(sin(t * (0.95 + seed_a * 1.9) + seed_b * 18.0) * 0.5 + 0.5, 0.0), 3.0);
        // Mix pinpoint distant sparks with very few soft closer bokeh orbs
        let near_bokeh = pow(seed_c, 2.2);
        size = mix(0.007, 0.022, near_bokeh);
        col = mix(vec3<f32>(1.0, 0.78, 0.34), vec3<f32>(0.90, 0.96, 0.56), seed_a * 0.22);
        alpha = u.astro_and_particles.z * keep * pulse * mix(0.45, 0.78, 1.0 - near_bokeh * 0.45);
        rot = 0.0;
    } else {
        // Sparse, graceful tumbling flower petals swept diagonally by the wind
        let fall_speed = 0.028 + seed_b * 0.032;
        let drift_speed = (0.040 + seed_a * 0.040) * (0.55 + wind * 0.78);
        let x = fract(seed_a + t * drift_speed + sin(t * (0.85 + seed_c * 0.9) + seed_b * 12.0) * 0.022);
        let y = fract(seed_b + t * fall_speed);
        uv = vec2<f32>(x, y) + px * (0.18 + seed_c * 0.28);
        size = 0.0065 + pow(seed_c, 1.4) * 0.011;
        let lit = clamp(u.ambient_color.rgb * 0.75 + u.sun_color.rgb * 0.95, vec3<f32>(0.18), vec3<f32>(1.25));
        col = petal_color(seed_a + seed_b) * lit;
        let edge_fade = smoothstep(0.0, 0.12, y) * (1.0 - smoothstep(0.86, 1.0, y))
            * smoothstep(0.0, 0.06, x) * (1.0 - smoothstep(0.94, 1.0, x));
        let keep = select(1.0, 0.0, seed_c < 0.46);
        alpha = u.astro_and_particles.w * edge_fade * keep * (0.45 + seed_c * 0.42);
        rot = t * (1.2 + seed_c * 1.9) + seed_a * 6.283;
        tumble = 0.36 + 0.64 * abs(cos(t * (1.6 + seed_a * 1.7) + seed_b * 9.0));
    }

    let cur = u.cursor_and_state.xy;
    let cur_energy = u.cursor_and_state.w;

    // Gentle firefly companionship: nearby night fireflies softly drift toward the cursor!
    if is_firefly && cur_energy > 0.04 {
        var to_cur = cur - uv;
        to_cur.x *= aspect;
        let cd = length(to_cur);
        let attract = smoothstep(0.42, 0.05, cd) * cur_energy * 0.28;
        let orbit_ang = t * 1.4 + seed_a * 6.283;
        let orbit = vec2<f32>(cos(orbit_ang) / aspect, sin(orbit_ang)) * 0.024 * attract;
        uv += (cur - uv) * attract + orbit;
        alpha = clamp(alpha + attract * 0.50 * u.astro_and_particles.z, 0.0, 1.0);
    }

    // Mouse breeze impulse deflects nearby petals and fireflies gracefully
    for (var i = 0; i < 8; i++) {
        let imp = u.impulses[i];
        if imp.z > 0.01 {
            var d = uv - imp.xy;
            d.x *= aspect;
            let dist = length(d);
            let influence = imp.z * exp(-pow((dist - imp.w * 0.45) / (0.14 + imp.w * 0.28), 2.0));
            if dist > 0.001 {
                uv += vec2<f32>(d.x / aspect, d.y) / dist * influence * 0.095;
            }
        }
    }

    let c = cos(rot);
    let s = sin(rot);
    let squeezed = vec2<f32>(corner.x * tumble, corner.y);
    let rotated = vec2<f32>(squeezed.x * c - squeezed.y * s, squeezed.x * s + squeezed.y * c);
    let offset = vec2<f32>(rotated.x / aspect, rotated.y) * size;
    let final_uv = uv + offset;

    var out: VsOut;
    out.pos = vec4<f32>(final_uv.x * 2.0 - 1.0, 1.0 - final_uv.y * 2.0, 0.0, 1.0);
    out.local = corner;
    out.color = col;
    out.alpha = alpha;
    out.kind = select(0.0, 1.0, is_firefly);
    out.phase = seed_a;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if in.alpha <= 0.004 {
        discard;
    }

    // Convert perceptual color to linear space for the sRGB render target.
    let lin_col = pow(clamp(in.color, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));

    if in.kind > 0.5 {
        // Silky-round firefly orb: radial window guarantees ZERO square quad clipping!
        let d = length(in.local);
        let radial_cut = 1.0 - smoothstep(0.55, 1.0, d);
        if radial_cut <= 0.001 {
            discard;
        }
        let core = exp(-d * d * 14.0);
        let halo = exp(-d * d * 3.8) * 0.52;
        let a = (core + halo) * radial_cut * in.alpha;
        return vec4<f32>(lin_col * (1.0 + core * 1.9), a);
    }

    // Sculpted asymmetric curved rose/peony petal silhouette with gentle tip taper & vein shading
    var p = in.local;
    let taper = mix(0.62, 1.15, clamp((p.y + 1.0) * 0.5, 0.0, 1.0));
    p.x /= max(taper, 0.25);
    p.x += sin(p.y * 2.4 + in.phase * 6.28) * 0.14; // delicate organic curl
    let d = length(vec2<f32>(p.x * 1.25, p.y * 1.08));
    let shape = 1.0 - smoothstep(0.62, 0.96, d);
    if shape <= 0.005 {
        discard;
    }
    let sheen = 0.78 + 0.30 * smoothstep(-0.6, 0.8, p.y - p.x * 0.4);
    return vec4<f32>(lin_col * sheen, shape * in.alpha);
}
