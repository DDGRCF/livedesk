//! Lightweight configuration loader/saver.
//! Reads once on startup and writes only when user settings change (zero background disk I/O).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterPreference {
    /// Strict priority: Discrete GPU -> Integrated GPU -> Virtual GPU -> Software (WARP / llvmpipe).
    Auto,
    /// Laptop battery-friendly mode: Integrated GPU -> Discrete GPU -> Software.
    PreferIntegrated,
    /// Force CPU software renderer (useful for verifying low-end fallback).
    ForceSoftware,
}

impl Default for AdapterPreference {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub adapter_preference: AdapterPreference,
    /// Fixed hour override (0.0..24.0). None = follow real system clock.
    pub fixed_hour: Option<f32>,
    /// Time demo multiplier when previewing transitions (e.g. 1440.0 = 1 full day per minute).
    pub time_speed: f32,
    /// Parallax displacement multiplier (0.0..2.0).
    pub parallax_strength: f32,
    /// Wind strength multiplier (0.0..2.5).
    pub wind_strength: f32,
    /// Optional cap for active FPS (None = auto from GPU tier).
    pub max_fps: Option<u32>,
    /// Optional cap for idle FPS when mouse is still (None = auto from GPU tier).
    pub idle_fps: Option<u32>,
    /// Auto-pause rendering (0% GPU) when a fullscreen app or game is active on Windows.
    pub pause_on_fullscreen: bool,
    /// Lower FPS slightly when laptop is running on battery.
    pub battery_saver: bool,
    /// Show subtle ancient distant ember glow in the mist.
    pub distant_mystery_glow: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            adapter_preference: AdapterPreference::Auto,
            fixed_hour: None,
            time_speed: 1.0,
            parallax_strength: 1.0,
            wind_strength: 1.0,
            max_fps: None,
            idle_fps: None,
            pause_on_fullscreen: true,
            battery_saver: true,
            distant_mystery_glow: true,
        }
    }
}

impl Config {
    pub fn config_path() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var_os("APPDATA")
                .map(|p| PathBuf::from(p).join("livedesk").join("config.toml"))
        }
        #[cfg(not(windows))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                Some(PathBuf::from(xdg).join("livedesk").join("config.toml"))
            } else {
                std::env::var_os("HOME")
                    .map(|p| PathBuf::from(p).join(".config").join("livedesk").join("config.toml"))
            }
        }
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match toml::from_str::<Config>(&content) {
            Ok(cfg) => cfg,
            Err(err) => {
                log::warn!("配置文件解析失败 ({}): {}，使用默认配置", path.display(), err);
                Self::default()
            }
        }
    }

    #[allow(dead_code)]
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, body)
    }
}
