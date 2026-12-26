//! Five-period continuous time-of-day lighting model.
//! Seamlessly interpolates across: 清晨 -> 上午 -> 下午 -> 黄昏 -> 夜晚 -> 清晨 (wraps at 24:00).

use chrono::{Local, Timelike};

#[derive(Debug, Clone, Copy)]
pub struct LightingParams {
    pub hour: f32,
    pub period_name: &'static str,

    pub sun_color: [f32; 3],

    pub dew_sparkle: f32,
    pub firefly_alpha: f32,
    pub night_factor: f32,
}

#[derive(Clone, Copy)]
struct Keyframe {
    hour: f32,
    sun_color: [f32; 3],
    dew_sparkle: f32,
    firefly_alpha: f32,
    night_factor: f32,
}

// 按当地时间循环插值，跨午夜也保持连续。
const KEYFRAMES: &[Keyframe] = &[
    // 00:00 深夜：梦幻靛蓝紫星月夜，清透银蓝与微粉花光
    Keyframe {
        hour: 0.0,
        sun_color: [0.74, 0.80, 1.00],
        dew_sparkle: 0.38,
        firefly_alpha: 1.00,
        night_factor: 0.95,
    },
    // 04:45 破晓前：柔雾薰衣草紫与薄青交融
    Keyframe {
        hour: 4.75,
        sun_color: [0.92, 0.74, 0.88],
        dew_sparkle: 0.58,
        firefly_alpha: 0.52,
        night_factor: 0.62,
    },
    // 06:30 清晨：珍珠粉紫与冰蓝晨雾，花瓣露珠晶莹透亮
    Keyframe {
        hour: 6.5,
        sun_color: [1.00, 0.88, 0.90],
        dew_sparkle: 1.00,
        firefly_alpha: 0.08,
        night_factor: 0.10,
    },
    // 09:45 上午：清透春水蓝与鲜活薄荷祖母绿，童话通透日光
    Keyframe {
        hour: 9.75,
        sun_color: [1.00, 0.98, 0.95],
        dew_sparkle: 0.68,
        firefly_alpha: 0.0,
        night_factor: 0.0,
    },
    // 14:45 下午：珍珠柔光与浪漫淡粉青绿，梦幻不发黄
    Keyframe {
        hour: 14.75,
        sun_color: [1.00, 0.94, 0.90],
        dew_sparkle: 0.52,
        firefly_alpha: 0.0,
        night_factor: 0.0,
    },
    // 18:30 黄昏：浪漫玫瑰粉紫与香槟晚霞（告别暗黄褐色！）
    Keyframe {
        hour: 18.5,
        sun_color: [1.00, 0.76, 0.80],
        dew_sparkle: 0.72,
        firefly_alpha: 0.48,
        night_factor: 0.30,
    },
    // 20:30 暮夜：深邃薰衣草靛蓝，月光温柔洒向花海
    Keyframe {
        hour: 20.5,
        sun_color: [0.76, 0.82, 1.00],
        dew_sparkle: 0.42,
        firefly_alpha: 0.96,
        night_factor: 0.86,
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
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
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

    let night_factor = lerp(a.night_factor, b.night_factor, t);
    LightingParams {
        hour: h,
        period_name: period_name(h),
        sun_color: lerp3(a.sun_color, b.sun_color, t),
        dew_sparkle: lerp(a.dew_sparkle, b.dew_sparkle, t),
        firefly_alpha: lerp(a.firefly_alpha, b.firefly_alpha, t),
        night_factor,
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
        assert!((a.sun_color[1] - b.sun_color[1]).abs() < 0.02);
        assert!((a.night_factor - b.night_factor).abs() < 0.02);
        assert!((a.firefly_alpha - b.firefly_alpha).abs() < 0.02);
    }

    #[test]
    fn test_day_vs_night_lighting() {
        let morning = evaluate(6.5);
        let noon = evaluate(10.0);
        let dusk = evaluate(18.5);
        let night = evaluate(23.5);
        assert!(morning.dew_sparkle > noon.dew_sparkle);
        assert!(dusk.sun_color[1] < noon.sun_color[1]);
        assert!(night.firefly_alpha > 0.8);
        assert!(noon.firefly_alpha < 0.01);
    }
}
