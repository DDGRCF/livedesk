//! Five-period continuous time-of-day lighting model.
//! Seamlessly interpolates across: 清晨 -> 上午 -> 下午 -> 黄昏 -> 夜晚 -> 清晨 (wraps at 24:00).

use chrono::{Local, Timelike};

#[derive(Debug, Clone, Copy)]
pub struct LightingParams {
    pub hour: f32,
    pub period_name: &'static str,

    pub sky_top: [f32; 3],
    pub sky_horizon: [f32; 3],
    pub sun_color: [f32; 3],
    pub ambient_color: [f32; 3],
    pub shadow_tint: [f32; 3],
    pub mist_color: [f32; 3],

    /// Normalized direction toward primary light (sun during day, moon at night).
    pub light_dir: [f32; 2],
    /// Screen UV position (0..1) of sun/moon disc.
    pub disc_pos: [f32; 2],

    pub mist_density: f32,
    pub god_ray_strength: f32,
    pub backlight_strength: f32,
    pub dew_sparkle: f32,
    pub sun_glow: f32,
    pub moon_alpha: f32,
    pub star_alpha: f32,
    pub firefly_alpha: f32,
    pub petal_alpha: f32,
    pub night_factor: f32,
    pub distant_ember: f32,
    pub exposure: f32,
}

#[derive(Clone, Copy)]
struct Keyframe {
    hour: f32,
    sky_top: [f32; 3],
    sky_horizon: [f32; 3],
    sun_color: [f32; 3],
    ambient_color: [f32; 3],
    shadow_tint: [f32; 3],
    mist_color: [f32; 3],
    mist_density: f32,
    god_ray_strength: f32,
    backlight_strength: f32,
    dew_sparkle: f32,
    sun_glow: f32,
    moon_alpha: f32,
    star_alpha: f32,
    firefly_alpha: f32,
    petal_alpha: f32,
    night_factor: f32,
    distant_ember: f32,
    exposure: f32,
}

/// Ordered cyclic keyframes spanning 0.0..24.0.
/// Luminous, romantic French fairy-tale palette (La Belle et la Bête + Miyazaki spring dream):
/// soft pearl, blush rose, lavender mist, crisp mint-emerald, enchanted indigo — never muddy brown-yellow!
const KEYFRAMES: &[Keyframe] = &[
    // 00:00 深夜：梦幻靛蓝紫星月夜，清透银蓝与微粉花光
    Keyframe {
        hour: 0.0,
        sky_top: [0.065, 0.082, 0.225],
        sky_horizon: [0.195, 0.225, 0.425],
        sun_color: [0.74, 0.80, 1.00],
        ambient_color: [0.24, 0.28, 0.46],
        shadow_tint: [0.065, 0.082, 0.185],
        mist_color: [0.28, 0.32, 0.52],
        mist_density: 0.50,
        god_ray_strength: 0.18,
        backlight_strength: 0.48,
        dew_sparkle: 0.38,
        sun_glow: 0.32,
        moon_alpha: 0.95,
        star_alpha: 0.95,
        firefly_alpha: 1.00,
        petal_alpha: 0.32,
        night_factor: 0.95,
        distant_ember: 0.92,
        exposure: 1.06,
    },
    // 04:45 破晓前：柔雾薰衣草紫与薄青交融
    Keyframe {
        hour: 4.75,
        sky_top: [0.155, 0.145, 0.335],
        sky_horizon: [0.465, 0.365, 0.545],
        sun_color: [0.92, 0.74, 0.88],
        ambient_color: [0.34, 0.32, 0.48],
        shadow_tint: [0.105, 0.105, 0.225],
        mist_color: [0.48, 0.42, 0.58],
        mist_density: 0.56,
        god_ray_strength: 0.28,
        backlight_strength: 0.55,
        dew_sparkle: 0.58,
        sun_glow: 0.40,
        moon_alpha: 0.38,
        star_alpha: 0.34,
        firefly_alpha: 0.52,
        petal_alpha: 0.48,
        night_factor: 0.62,
        distant_ember: 0.58,
        exposure: 1.05,
    },
    // 06:30 清晨：珍珠粉紫与冰蓝晨雾，花瓣露珠晶莹透亮
    Keyframe {
        hour: 6.5,
        sky_top: [0.42, 0.56, 0.82],
        sky_horizon: [0.98, 0.82, 0.88],
        sun_color: [1.00, 0.88, 0.90],
        ambient_color: [0.58, 0.60, 0.70],
        shadow_tint: [0.22, 0.28, 0.42],
        mist_color: [0.88, 0.84, 0.92],
        mist_density: 0.52,
        god_ray_strength: 0.74,
        backlight_strength: 0.88,
        dew_sparkle: 1.00,
        sun_glow: 0.72,
        moon_alpha: 0.0,
        star_alpha: 0.0,
        firefly_alpha: 0.08,
        petal_alpha: 0.78,
        night_factor: 0.10,
        distant_ember: 0.12,
        exposure: 1.06,
    },
    // 09:45 上午：清透春水蓝与鲜活薄荷祖母绿，童话通透日光
    Keyframe {
        hour: 9.75,
        sky_top: [0.34, 0.62, 0.90],
        sky_horizon: [0.86, 0.93, 0.96],
        sun_color: [1.00, 0.98, 0.95],
        ambient_color: [0.62, 0.70, 0.68],
        shadow_tint: [0.18, 0.30, 0.32],
        mist_color: [0.84, 0.90, 0.94],
        mist_density: 0.34,
        god_ray_strength: 0.46,
        backlight_strength: 0.68,
        dew_sparkle: 0.68,
        sun_glow: 0.58,
        moon_alpha: 0.0,
        star_alpha: 0.0,
        firefly_alpha: 0.0,
        petal_alpha: 0.92,
        night_factor: 0.0,
        distant_ember: 0.0,
        exposure: 1.05,
    },
    // 14:45 下午：珍珠柔光与浪漫淡粉青绿，梦幻不发黄
    Keyframe {
        hour: 14.75,
        sky_top: [0.38, 0.58, 0.86],
        sky_horizon: [0.95, 0.90, 0.92],
        sun_color: [1.00, 0.94, 0.90],
        ambient_color: [0.62, 0.64, 0.66],
        shadow_tint: [0.20, 0.27, 0.32],
        mist_color: [0.88, 0.86, 0.92],
        mist_density: 0.38,
        god_ray_strength: 0.54,
        backlight_strength: 0.74,
        dew_sparkle: 0.52,
        sun_glow: 0.64,
        moon_alpha: 0.0,
        star_alpha: 0.0,
        firefly_alpha: 0.0,
        petal_alpha: 0.96,
        night_factor: 0.0,
        distant_ember: 0.02,
        exposure: 1.05,
    },
    // 18:30 黄昏：浪漫玫瑰粉紫与香槟晚霞（告别暗黄褐色！）
    Keyframe {
        hour: 18.5,
        sky_top: [0.34, 0.28, 0.58],
        sky_horizon: [0.98, 0.68, 0.76],
        sun_color: [1.00, 0.76, 0.80],
        ambient_color: [0.54, 0.42, 0.58],
        shadow_tint: [0.18, 0.16, 0.30],
        mist_color: [0.84, 0.66, 0.78],
        mist_density: 0.48,
        god_ray_strength: 0.82,
        backlight_strength: 1.00,
        dew_sparkle: 0.72,
        sun_glow: 0.84,
        moon_alpha: 0.10,
        star_alpha: 0.16,
        firefly_alpha: 0.48,
        petal_alpha: 0.86,
        night_factor: 0.30,
        distant_ember: 0.55,
        exposure: 1.06,
    },
    // 20:30 暮夜：深邃薰衣草靛蓝，月光温柔洒向花海
    Keyframe {
        hour: 20.5,
        sky_top: [0.10, 0.12, 0.29],
        sky_horizon: [0.28, 0.28, 0.49],
        sun_color: [0.76, 0.82, 1.00],
        ambient_color: [0.28, 0.30, 0.48],
        shadow_tint: [0.08, 0.09, 0.20],
        mist_color: [0.36, 0.36, 0.56],
        mist_density: 0.48,
        god_ray_strength: 0.24,
        backlight_strength: 0.52,
        dew_sparkle: 0.42,
        sun_glow: 0.36,
        moon_alpha: 0.88,
        star_alpha: 0.86,
        firefly_alpha: 0.96,
        petal_alpha: 0.36,
        night_factor: 0.86,
        distant_ember: 0.88,
        exposure: 1.06,
    },
];

pub fn current_local_hour() -> f32 {
    let now = Local::now();
    now.hour() as f32
        + now.minute() as f32 / 60.0
        + now.second() as f32 / 3600.0
        + now.nanosecond() as f32 / 3.6e12
}

pub fn period_name(hour: f32) -> &'static str {
    let h = hour.rem_euclid(24.0);
    if (5.5..8.0).contains(&h) {
        "清晨"
    } else if (8.0..12.0).contains(&h) {
        "上午"
    } else if (12.0..17.5).contains(&h) {
        "下午"
    } else if (17.5..20.0).contains(&h) {
        "黄昏"
    } else {
        "夜晚"
    }
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

/// Evaluate smoothly interpolated lighting parameters for any hour in 0..24.
pub fn evaluate(hour: f32) -> LightingParams {
    let h = hour.rem_euclid(24.0);
    let n = KEYFRAMES.len();

    let mut idx0 = n - 1;
    let mut idx1 = 0;
    for i in 0..n {
        let next = (i + 1) % n;
        let h0 = KEYFRAMES[i].hour;
        let h1 = if next == 0 {
            KEYFRAMES[next].hour + 24.0
        } else {
            KEYFRAMES[next].hour
        };
        let hc = if h < KEYFRAMES[0].hour { h + 24.0 } else { h };
        if hc >= h0 && hc <= h1 {
            idx0 = i;
            idx1 = next;
            break;
        }
    }

    let a = KEYFRAMES[idx0];
    let b = KEYFRAMES[idx1];
    let h0 = a.hour;
    let h1 = if idx1 == 0 { b.hour + 24.0 } else { b.hour };
    let hc = if h < h0 { h + 24.0 } else { h };
    let span = (h1 - h0).max(0.001);
    let t = smoothstep01((hc - h0) / span);

    // Sun travels East (right-back) -> Zenith -> West (left-back) between 5:30 and 19:30.
    // Moon gently arcs across the night sky.
    let night_factor = lerp(a.night_factor, b.night_factor, t);
    let day_progress = ((h - 5.5) / 14.0).clamp(0.0, 1.0);
    let sun_x = lerp(0.84, 0.16, day_progress);
    let sun_y = 0.56 - (day_progress * std::f32::consts::PI).sin() * 0.40;

    let moon_hour = if h >= 19.5 { h - 19.5 } else { h + 4.5 };
    let moon_progress = (moon_hour / 10.5).clamp(0.0, 1.0);
    let moon_x = lerp(0.76, 0.24, moon_progress);
    let moon_y = 0.40 - (moon_progress * std::f32::consts::PI).sin() * 0.23;

    // Smoothly blend between sun and moon origin (zero sudden snap around dusk/dawn).
    let disc_blend = smoothstep01((night_factor - 0.32) / 0.36);
    let disc_pos = [
        lerp(sun_x, moon_x, disc_blend),
        lerp(sun_y, moon_y, disc_blend),
    ];

    let dx = (disc_pos[0] - 0.5) * 1.4;
    let dy = (0.72 - disc_pos[1]).max(0.15);
    let inv_len = 1.0 / (dx * dx + dy * dy).sqrt();
    let light_dir = [dx * inv_len, dy * inv_len];

    LightingParams {
        hour: h,
        period_name: period_name(h),
        sky_top: lerp3(a.sky_top, b.sky_top, t),
        sky_horizon: lerp3(a.sky_horizon, b.sky_horizon, t),
        sun_color: lerp3(a.sun_color, b.sun_color, t),
        ambient_color: lerp3(a.ambient_color, b.ambient_color, t),
        shadow_tint: lerp3(a.shadow_tint, b.shadow_tint, t),
        mist_color: lerp3(a.mist_color, b.mist_color, t),
        light_dir,
        disc_pos,
        mist_density: lerp(a.mist_density, b.mist_density, t),
        god_ray_strength: lerp(a.god_ray_strength, b.god_ray_strength, t),
        backlight_strength: lerp(a.backlight_strength, b.backlight_strength, t),
        dew_sparkle: lerp(a.dew_sparkle, b.dew_sparkle, t),
        sun_glow: lerp(a.sun_glow, b.sun_glow, t),
        moon_alpha: lerp(a.moon_alpha, b.moon_alpha, t),
        star_alpha: lerp(a.star_alpha, b.star_alpha, t),
        firefly_alpha: lerp(a.firefly_alpha, b.firefly_alpha, t),
        petal_alpha: lerp(a.petal_alpha, b.petal_alpha, t),
        night_factor,
        distant_ember: lerp(a.distant_ember, b.distant_ember, t),
        exposure: lerp(a.exposure, b.exposure, t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_period_names() {
        assert_eq!(period_name(6.5), "清晨");
        assert_eq!(period_name(9.5), "上午");
        assert_eq!(period_name(14.5), "下午");
        assert_eq!(period_name(18.5), "黄昏");
        assert_eq!(period_name(22.0), "夜晚");
        assert_eq!(period_name(2.0), "夜晚");
    }

    #[test]
    fn test_midnight_continuity() {
        let a = evaluate(23.99);
        let b = evaluate(0.01);
        assert!((a.night_factor - b.night_factor).abs() < 0.02);
        assert!((a.sky_top[2] - b.sky_top[2]).abs() < 0.02);
        assert!((a.firefly_alpha - b.firefly_alpha).abs() < 0.02);
    }

    #[test]
    fn test_day_vs_night_lighting() {
        let morning = evaluate(6.5);
        let noon = evaluate(10.0);
        let dusk = evaluate(18.5);
        let night = evaluate(23.5);
        assert!(morning.dew_sparkle > noon.dew_sparkle);
        assert!(dusk.backlight_strength > noon.backlight_strength);
        assert!(night.firefly_alpha > 0.8);
        assert!(noon.firefly_alpha < 0.01);
    }
}
