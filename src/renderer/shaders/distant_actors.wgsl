// Independent Distant & Midground Interactive Actors Shader
// Rendered AFTER `bg_clean` and BEFORE foreground roses/hanging vines for TRUE 2.5D depth occlusion!
// Kinds:
//   0 = Woodland Bird (graceful dual-wing flapping silhouette soaring across misty valley)
//   1 = Meadow Butterfly (delicate fluttering wings in cream/champagne/sky-blue)
//   2 = Castle Fairy Lantern / Spirit Wisp (warm golden glowing orb rising from chateau towers)
//   3 = Stirred Valley Mist Curl (ethereal soft haze curl rising from forest/gorge)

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

struct VsIn {
    @builtin(vertex_index) vid: u32,
    @location(0) pos_size_rot: vec4<f32>, // xy=world UV, z=size, w=tilt rad
    @location(1) state: vec4<f32>,        // x=kind, y=phase, z=alpha, w=seed
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) kind: i32,
    @location(2) phase: f32,
    @location(3) alpha: f32,
    @location(4) seed: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );
    let q = quad[in.vid];
    let aspect = u.time_and_wind.z;
    let sz = in.pos_size_rot.z;
    let c = cos(in.pos_size_rot.w);
    let s = sin(in.pos_size_rot.w);
    let rot = vec2<f32>(q.x * c - q.y * s, q.x * s + q.y * c);
    let screen_uv = in.pos_size_rot.xy + vec2<f32>(rot.x / aspect, rot.y) * sz;

    var out: VsOut;
    out.pos = vec4<f32>(screen_uv.x * 2.0 - 1.0, 1.0 - screen_uv.y * 2.0, 0.0, 1.0);
    out.local = q;
    out.kind = i32(round(in.state.x));
    out.phase = in.state.y;
    out.alpha = in.state.z;
    out.seed = in.state.w;
    return out;
}

fn srgb_to_lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if in.alpha <= 0.004 {
        discard;
    }

    let p = in.local;
    let night = u.time_and_wind.w;
    let sun_l = srgb_to_lin(u.sun_color.rgb);
    let mist_l = srgb_to_lin(u.mist_color.rgb);

    // ------------------------------------------------------------------
    // Kind 0: Distant woodland bird silhouette with crisp flapping arched wings
    // ------------------------------------------------------------------
    if in.kind == 0 {
        let flap = sin(in.phase);
        let ax = abs(p.x);
        if ax > 0.96 {
            discard;
        }
        // Graceful seagull/swallow wing arch moving up & down with `flap`
        let wing_y = -0.18 * sin(ax * 2.8) * (0.45 + 0.75 * flap) + ax * ax * 0.28 * (-flap);
        let thickness = mix(0.14, 0.035, ax);
        let d_wing = abs(p.y - wing_y);
        let wing_a = 1.0 - smoothstep(thickness * 0.55, thickness * 1.15, d_wing);
        let body = 1.0 - smoothstep(0.10, 0.18, length(vec2<f32>(p.x * 1.8, p.y * 1.2)));
        let shape = max(wing_a, body);
        if shape <= 0.02 {
            discard;
        }
        // Subtle atmospheric silhouette blended into misty distance (never harsh black!)
        let dark_sil = mix(srgb_to_lin(vec3<f32>(0.10, 0.13, 0.15)), mist_l * 0.55, 0.35);
        let sun_rim = sun_l * smoothstep(-0.1, 0.4, -p.y) * 0.20 * (1.0 - night);
        return vec4<f32>(dark_sil + sun_rim, shape * in.alpha * 0.88);
    }

    // ------------------------------------------------------------------
    // Kind 1: Delicate fluttering meadow butterfly (cream/champagne/soft periwinkle)
    // ------------------------------------------------------------------
    if in.kind == 1 {
        let flap = 0.25 + 0.75 * abs(sin(in.phase));
        let bx = abs(p.x) / max(flap, 0.22);
        let upper = length(vec2<f32>((bx - 0.38) * 1.35, (p.y + 0.22) * 1.55));
        let lower = length(vec2<f32>((bx - 0.28) * 1.65, (p.y - 0.24) * 1.85));
        let wing = max(1.0 - smoothstep(0.32, 0.52, upper), 1.0 - smoothstep(0.24, 0.42, lower));
        let body = 1.0 - smoothstep(0.05, 0.10, length(vec2<f32>(p.x * 3.5, p.y * 1.1)));
        let shape = max(wing, body);
        if shape <= 0.02 {
            discard;
        }
        var bcol = vec3<f32>(0.97, 0.92, 0.76);
        if in.seed > 0.65 {
            bcol = vec3<f32>(0.80, 0.86, 0.98);
        } else if in.seed > 0.35 {
            bcol = vec3<f32>(0.98, 0.82, 0.78);
        }
        let lit = srgb_to_lin(bcol) * (0.45 + 0.75 * sun_l) * (1.0 - night * 0.55);
        let final_col = mix(lit, srgb_to_lin(vec3<f32>(0.15, 0.12, 0.10)), body * 0.8);
        return vec4<f32>(final_col, shape * in.alpha * 0.92);
    }

    // ------------------------------------------------------------------
    // Kind 2: Rising castle fairy-lantern / golden spirit wisp (dusk & night)
    // ------------------------------------------------------------------
    if in.kind == 2 {
        let d = length(p);
        let cut = 1.0 - smoothstep(0.55, 1.0, d);
        if cut <= 0.002 {
            discard;
        }
        let flicker = 0.75 + 0.25 * sin(in.phase * 2.2);
        let core = exp(-d * d * 16.0);
        let halo = exp(-d * d * 3.6) * 0.46;
        let col = srgb_to_lin(vec3<f32>(1.0, 0.78, 0.36)) * (0.95 + core * 2.1);
        return vec4<f32>(col, (core + halo) * cut * flicker * in.alpha);
    }

    // ------------------------------------------------------------------
    // Kind 3: Ethereal rising valley mist curl
    // ------------------------------------------------------------------
    let d = length(vec2<f32>(p.x * 0.78, p.y * 1.25));
    let wisp = exp(-d * d * 3.8) * (1.0 - smoothstep(0.55, 1.0, d));
    if wisp <= 0.004 {
        discard;
    }
    let mcol = mix(mist_l, sun_l, 0.22 * (1.0 - night));
    return vec4<f32>(mcol, wisp * in.alpha * 0.24);
}
