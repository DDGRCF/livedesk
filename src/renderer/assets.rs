#![forbid(unsafe_code)]
//! Lightweight asset loader for the independent-entity 2.5D scene graph:
//! - Loads unobstructed background (`bg_clean.jpg` or fallback `scene.jpg`) + compact sky mask
//! - Loads 5 independent RGBA botanical cutouts into a single compact `texture_2d_array`
//! All CPU pixel buffers are dropped immediately after GPU upload!

use crate::renderer::RenderTier;
use crate::scene::entities::SPRITE_COUNT;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};

pub struct LoadedScene {
    pub width: u32,
    pub height: u32,
    pub rgba_srgb: Vec<u8>,
    pub mask_width: u32,
    pub mask_height: u32,
    pub mask_rgba: Vec<u8>,
    pub source_path: PathBuf,
    /// Optional 5-layer RGBA8 texture array for independent botanical entities.
    pub sprite_size: u32,
    pub sprite_layers_rgba: Option<Vec<u8>>,
    /// Optional 2-layer RGBA8 cinema VFX atmospheric cards (`cloud_bank.png`, `valley_mist.png`).
    pub atmo_width: u32,
    pub atmo_height: u32,
    pub atmo_layers_rgba: Option<Vec<u8>>,
}

const ENTITY_FILES: [&str; SPRITE_COUNT] = [
    "entities/rose_cluster.png",
    "entities/peony_hydrangea.png",
    "entities/poppy_bluebell.png",
    "entities/fern_frond.png",
    "entities/hanging_vine.png",
];

fn asset_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("assets/scene_flower_hill")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("assets/scene_flower_hill"));
            if let Some(parent) = dir.parent().and_then(|p| p.parent()) {
                roots.push(parent.join("assets/scene_flower_hill"));
            }
        }
    }
    roots
}

fn find_bg_and_root() -> Option<(PathBuf, PathBuf)> {
    let names = ["bg_clean.jpg", "bg_clean.png", "scene.jpg", "scene.png"];
    for root in asset_roots() {
        for name in names {
            let p = root.join(name);
            if p.is_file() {
                return Some((root, p));
            }
        }
    }
    None
}

fn max_width_for_tier(tier: RenderTier) -> u32 {
    match tier {
        RenderTier::High => 2560,
        RenderTier::Medium => 1600,
        RenderTier::Software => 1280,
    }
}

fn sprite_size_for_tier(tier: RenderTier) -> u32 {
    match tier {
        RenderTier::High => 512,
        RenderTier::Medium => 384,
        RenderTier::Software => 256,
    }
}

pub fn load_scene_for_tier(tier: RenderTier) -> Option<LoadedScene> {
    let (root, bg_path) = find_bg_and_root()?;
    match load_from_paths(&root, &bg_path, max_width_for_tier(tier), sprite_size_for_tier(tier)) {
        Ok(scene) => Some(scene),
        Err(err) => {
            log::warn!("加载场景原画失败 ({}): {}，回退程序化场景", bg_path.display(), err);
            None
        }
    }
}

fn load_sprite_array(root: &Path, sprite_size: u32) -> Option<Vec<u8>> {
    let layer_bytes = (sprite_size * sprite_size * 4) as usize;
    let mut out = Vec::with_capacity(layer_bytes * SPRITE_COUNT);
    for rel in ENTITY_FILES {
        let p = root.join(rel);
        if !p.is_file() {
            log::warn!("缺少独立元件贴图 {}，跳过实体层", p.display());
            return None;
        }
        let img = image::open(&p).ok()?;
        let rgba = if img.width() == sprite_size && img.height() == sprite_size {
            img.to_rgba8()
        } else {
            img.resize_exact(sprite_size, sprite_size, FilterType::Triangle)
                .to_rgba8()
        };
        out.extend_from_slice(&rgba.into_raw());
    }
    Some(out)
}

fn load_atmo_array(root: &Path, w: u32, h: u32) -> Option<Vec<u8>> {
    let files = ["entities/cloud_bank.png", "entities/valley_mist.png"];
    let mut out = Vec::with_capacity((w * h * 4) as usize * 2);
    for rel in files {
        let p = root.join(rel);
        if !p.is_file() {
            return None;
        }
        let img = image::open(&p).ok()?;
        let rgba = if img.width() == w && img.height() == h {
            img.to_rgba8()
        } else {
            img.resize_exact(w, h, FilterType::Triangle).to_rgba8()
        };
        out.extend_from_slice(&rgba.into_raw());
    }
    Some(out)
}

fn load_from_paths(
    root: &Path,
    path: &Path,
    max_width: u32,
    sprite_size: u32,
) -> Result<LoadedScene, String> {
    let mut img = image::open(path).map_err(|e| format!("解码失败: {e}"))?;
    if img.width() > max_width {
        let new_h = ((img.height() as f64 * max_width as f64) / img.width() as f64)
            .round()
            .max(1.0) as u32;
        img = img.resize_exact(max_width, new_h, FilterType::Triangle);
    }

    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();

    // Compact control mask for sky/clouds/meadow lighting (R=sky, G=meadow sway, B=warmth, A=depth).
    let mask_w = width.min(640);
    let mask_h = ((height as f64 * mask_w as f64) / width as f64)
        .round()
        .max(1.0) as u32;
    let small = image::imageops::resize(&rgba, mask_w, mask_h, FilterType::Triangle);
    let mut mask = vec![0u8; (mask_w * mask_h * 4) as usize];

    for y in 0..mask_h {
        let ny = y as f32 / (mask_h.max(1) as f32);
        let sky_y = smoothstep(0.50, 0.08, ny);
        for x in 0..mask_w {
            let nx = x as f32 / (mask_w.max(1) as f32);
            let p = small.get_pixel(x, y);
            let r = p[0] as f32 / 255.0;
            let g = p[1] as f32 / 255.0;
            let b = p[2] as f32 / 255.0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1e-4 { (max_c - min_c) / max_c } else { 0.0 };
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;

            let not_green = smoothstep(0.14, -0.02, g - r.max(b) * 0.98);
            let sky = (sky_y * smoothstep(0.36, 0.70, lum) * smoothstep(0.48, 0.14, sat) * not_green)
                .clamp(0.0, 1.0);

            // Distant chateau at ~(0.635, 0.475) stays 100% locked!
            let cdx = (nx - 0.635) / 0.09;
            let cdy = (ny - 0.475) / 0.08;
            let castle_lock = 1.0 - smoothstep(1.1, 0.4, (cdx * cdx + cdy * cdy).sqrt());

            let meadow_depth = ((1.0 - sky) * smoothstep(0.52, 0.96, ny) * castle_lock).clamp(0.0, 1.0);
            let sway = meadow_depth * 0.55;
            let warm = smoothstep(0.35, 0.80, lum) * (1.0 - sky);

            let idx = ((y * mask_w + x) * 4) as usize;
            mask[idx] = (sky * 255.0) as u8;
            mask[idx + 1] = (sway * 255.0) as u8;
            mask[idx + 2] = (warm * 255.0) as u8;
            mask[idx + 3] = (meadow_depth * 255.0) as u8;
        }
    }
    let blurred = box_blur_mask(&mask, mask_w as usize, mask_h as usize, 2);

    let sprite_layers_rgba = load_sprite_array(root, sprite_size);
    let (atmo_width, atmo_height) = if max_width <= 1280 {
        (512u32, 288u32)
    } else {
        (768u32, 432u32)
    };
    let atmo_layers_rgba = load_atmo_array(root, atmo_width, atmo_height);

    Ok(LoadedScene {
        width,
        height,
        rgba_srgb: rgba.into_raw(),
        mask_width: mask_w,
        mask_height: mask_h,
        mask_rgba: blurred,
        source_path: path.to_path_buf(),
        sprite_size,
        sprite_layers_rgba,
        atmo_width,
        atmo_height,
        atmo_layers_rgba,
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
