#![forbid(unsafe_code)]
//! Lightweight artwork loader + automatic zero-ML `fx_mask` builder (`R=sky, G=sway, B=flower, A=depth`).
//! All returned CPU pixel buffers are immediately dropped after GPU texture upload.

use crate::renderer::RenderTier;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};

pub struct LoadedScene {
    pub width: u32,
    pub height: u32,
    /// sRGB RGBA8 pixels (upload to `Rgba8UnormSrgb` so hardware decodes to linear cleanly).
    pub rgba_srgb: Vec<u8>,
    /// Linear RGBA8 mask (`R=sky, G=sway, B=flower_petal, A=pseudo_depth`) at mask resolution.
    pub mask_width: u32,
    pub mask_height: u32,
    pub mask_rgba: Vec<u8>,
    pub source_path: PathBuf,
}

fn candidate_paths() -> Vec<PathBuf> {
    let names = ["scene.jpg", "scene.jpeg", "scene.png", "scene.webp"];
    let mut roots = vec![PathBuf::from("assets/scene_flower_hill")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("assets/scene_flower_hill"));
            if let Some(parent) = dir.parent().and_then(|p| p.parent()) {
                roots.push(parent.join("assets/scene_flower_hill"));
            }
        }
    }

    let mut out = Vec::with_capacity(roots.len() * names.len());
    for root in roots {
        for name in names {
            out.push(root.join(name));
        }
    }
    out
}

pub fn find_scene_artwork() -> Option<PathBuf> {
    candidate_paths().into_iter().find(|p| p.is_file())
}

fn max_width_for_tier(tier: RenderTier) -> u32 {
    match tier {
        RenderTier::High => 2560,
        RenderTier::Medium => 1600,
        RenderTier::Software => 1280,
    }
}

pub fn load_scene_for_tier(tier: RenderTier) -> Option<LoadedScene> {
    let path = find_scene_artwork()?;
    match load_from_path(&path, max_width_for_tier(tier)) {
        Ok(scene) => Some(scene),
        Err(err) => {
            log::warn!("加载场景原画失败 ({}): {}，回退程序化场景", path.display(), err);
            None
        }
    }
}

fn load_from_path(path: &Path, max_width: u32) -> Result<LoadedScene, String> {
    let mut img = image::open(path).map_err(|e| format!("解码失败: {e}"))?;
    if img.width() > max_width {
        let new_h = ((img.height() as f64 * max_width as f64) / img.width() as f64)
            .round()
            .max(1.0) as u32;
        img = img.resize_exact(max_width, new_h, FilterType::Triangle);
    }

    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();

    // Build compact auxiliary control mask at <= 640px wide (~0.9 MB VRAM, zero ML models).
    let mask_w = width.min(640);
    let mask_h = ((height as f64 * mask_w as f64) / width as f64)
        .round()
        .max(1.0) as u32;
    let small = image::imageops::resize(&rgba, mask_w, mask_h, FilterType::Triangle);
    let mut mask = vec![0u8; (mask_w * mask_h * 4) as usize];

    for y in 0..mask_h {
        let ny = y as f32 / (mask_h.max(1) as f32);
        // Upper 50% can contain open sky; bottom and flanks contain lush enveloping foreground.
        let sky_y = smoothstep(0.56, 0.08, ny);
        for x in 0..mask_w {
            let nx = x as f32 / (mask_w.max(1) as f32);
            let p = small.get_pixel(x, y);
            let r = p[0] as f32 / 255.0;
            let g = p[1] as f32 / 255.0;
            let b = p[2] as f32 / 255.0;

            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1e-4 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;

            // R: Sky probability (bright, lower saturation, upper band, not strongly green).
            let not_green = smoothstep(0.14, -0.02, g - r.max(b) * 0.98);
            let bright = smoothstep(0.46, 0.76, lum);
            let low_sat = smoothstep(0.44, 0.14, sat);
            let sky = (sky_y * bright * low_sat * not_green).clamp(0.0, 1.0);

            // Distance from open center valley (stronger on left/right/bottom floral frame).
            let flank = smoothstep(0.18, 0.48, (nx - 0.5).abs());
            let bottom = smoothstep(0.46, 0.92, ny);
            let frame_weight = (flank * 0.85 + bottom * 0.90).clamp(0.0, 1.0);

            // A: Pseudo-depth (0 = distant sky/valley, 1 = close enveloping floral frame).
            let depth = ((1.0 - sky) * (bottom * 0.62 + flank * 0.48 + (1.0 - lum) * 0.10))
                .clamp(0.0, 1.0);

            // G: Botanical sway weight (0 in sky, gentle in meadow, strongest in foreground frame).
            let sway = ((1.0 - sky) * (0.16 + frame_weight * 0.84)).clamp(0.0, 1.0);

            // B: Flower petal likelihood (warm cream/pink/rose/lavender/gold, excluding foliage green).
            let non_foliage = smoothstep(0.06, -0.06, g - r * 1.06);
            let colorful_or_cream = smoothstep(0.24, 0.62, sat).max(smoothstep(0.62, 0.88, lum));
            let flower = ((1.0 - sky) * non_foliage * colorful_or_cream * (0.45 + 0.55 * smoothstep(0.30, 0.72, ny)))
                .clamp(0.0, 1.0);

            let idx = ((y * mask_w + x) * 4) as usize;
            mask[idx] = (sky * 255.0) as u8;
            mask[idx + 1] = (sway * 255.0) as u8;
            mask[idx + 2] = (flower * 255.0) as u8;
            mask[idx + 3] = (depth * 255.0) as u8;
        }
    }

    // One lightweight separable box blur pass on R (sky) & A (depth) to eliminate hard seams.
    let blurred = box_blur_mask(&mask, mask_w as usize, mask_h as usize, 2);

    Ok(LoadedScene {
        width,
        height,
        rgba_srgb: rgba.into_raw(),
        mask_width: mask_w,
        mask_height: mask_h,
        mask_rgba: blurred,
        source_path: path.to_path_buf(),
    })
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn box_blur_mask(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    let mut tmp = vec![0u8; src.len()];
    let mut dst = vec![0u8; src.len()];

    // Horizontal pass
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut sum = [0u32; 4];
            let count = (x1 - x0 + 1) as u32;
            for xi in x0..=x1 {
                let i = (row + xi) * 4;
                sum[0] += src[i] as u32;
                sum[1] += src[i + 1] as u32;
                sum[2] += src[i + 2] as u32;
                sum[3] += src[i + 3] as u32;
            }
            let o = (row + x) * 4;
            for c in 0..4 {
                tmp[o + c] = (sum[c] / count) as u8;
            }
        }
    }

    // Vertical pass
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        let count = (y1 - y0 + 1) as u32;
        for x in 0..w {
            let mut sum = [0u32; 4];
            for yi in y0..=y1 {
                let i = (yi * w + x) * 4;
                sum[0] += tmp[i] as u32;
                sum[1] += tmp[i + 1] as u32;
                sum[2] += tmp[i + 2] as u32;
                sum[3] += tmp[i + 3] as u32;
            }
            let o = (y * w + x) * 4;
            for c in 0..4 {
                dst[o + c] = (sum[c] / count) as u8;
            }
        }
    }

    dst
}
