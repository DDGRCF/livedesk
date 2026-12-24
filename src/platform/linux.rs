//! Linux desktop integration (zero heavy dependencies):
//! - Session detection (wlroots Wayland / GNOME Wayland / X11)
//! - X11 desktop wallpaper window type (`_NET_WM_WINDOW_TYPE_DESKTOP`) via winit X11 ext
//! - Low-overhead battery detection via `/sys/class/power_supply` (ignores wireless device batteries!)

use std::fs;
use std::path::Path;
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::window::{Fullscreen, WindowAttributes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxSession {
    /// Wayland compositor likely supporting `wlr-layer-shell` (Hyprland/Sway/Niri/River/Labwc/Wayfire).
    WaylandWlroots,
    /// GNOME Wayland (Mutter does not implement `wlr-layer-shell`).
    WaylandGnome,
    /// Other Wayland compositor (will still probe `wlr-layer-shell` at runtime).
    WaylandOther,
    /// Classic X11 session (`_NET_WM_WINDOW_TYPE_DESKTOP`).
    X11,
    Unknown,
}

impl LinuxSession {
    pub fn label(self) -> &'static str {
        match self {
            Self::WaylandWlroots => "Wayland (wlroots)",
            Self::WaylandGnome => "Wayland (GNOME)",
            Self::WaylandOther => "Wayland",
            Self::X11 => "X11",
            Self::Unknown => "未知会话",
        }
    }

    pub fn is_wayland(self) -> bool {
        matches!(
            self,
            Self::WaylandWlroots | Self::WaylandGnome | Self::WaylandOther
        )
    }
}

pub fn detect_session() -> LinuxSession {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let xdg_session_desktop = std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
    let combined_desktop = format!("{desktop} {xdg_session_desktop}").to_ascii_lowercase();

    let is_wayland = session_type.eq_ignore_ascii_case("wayland")
        || wayland_display.as_deref().is_some_and(|s| !s.is_empty());

    if is_wayland {
        if has_wlroots_env(&combined_desktop) {
            return LinuxSession::WaylandWlroots;
        }
        if combined_desktop.contains("gnome") || combined_desktop.contains("ubuntu") {
            return LinuxSession::WaylandGnome;
        }
        return LinuxSession::WaylandOther;
    }

    if session_type.eq_ignore_ascii_case("x11")
        || std::env::var("DISPLAY").is_ok_and(|s| !s.is_empty())
    {
        return LinuxSession::X11;
    }

    LinuxSession::Unknown
}

fn has_wlroots_env(combined_desktop_lower: &str) -> bool {
    for var in ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "NIRI_SOCKET", "LABWC_PID"] {
        if std::env::var(var).is_ok_and(|s| !s.is_empty()) {
            return true;
        }
    }
    for name in ["hyprland", "sway", "niri", "river", "wayfire", "labwc", "wlroots"] {
        if combined_desktop_lower.contains(name) {
            return true;
        }
    }
    false
}

/// Configure X11 desktop wallpaper window attributes (`_NET_WM_WINDOW_TYPE_DESKTOP`).
pub fn prepare_x11_wallpaper_attributes(attrs: WindowAttributes) -> (WindowAttributes, bool) {
    let session = detect_session();
    if session != LinuxSession::X11 {
        return (attrs, false);
    }
    let attrs = attrs
        .with_decorations(false)
        .with_x11_window_type(vec![WindowType::Desktop])
        .with_fullscreen(Some(Fullscreen::Borderless(None)));
    (attrs, true)
}

/// Pure sysfs battery check. Skips peripheral batteries (`scope = "Device"`, e.g. wireless mouse).
pub fn is_on_battery() -> bool {
    is_on_battery_in_dir(Path::new("/sys/class/power_supply"))
}

pub fn is_on_battery_in_dir(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = fs::read_to_string(path.join("type")) else {
            continue;
        };
        if !kind.trim().eq_ignore_ascii_case("Battery") {
            continue;
        }
        // Ignore wireless mice/keyboards/headsets (`scope == "Device"`).
        if let Ok(scope) = fs::read_to_string(path.join("scope")) {
            if scope.trim().eq_ignore_ascii_case("Device") {
                continue;
            }
        }
        if let Ok(status) = fs::read_to_string(path.join("status")) {
            if status.trim().eq_ignore_ascii_case("Discharging") {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_battery_ignores_device_scope() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("livedesk_bat_test_{stamp}"));
        let mouse = dir.join("hidpp_battery_0");
        let sys_bat = dir.join("BAT0");
        fs::create_dir_all(&mouse).unwrap();
        fs::create_dir_all(&sys_bat).unwrap();

        fs::write(mouse.join("type"), "Battery\n").unwrap();
        fs::write(mouse.join("scope"), "Device\n").unwrap();
        fs::write(mouse.join("status"), "Discharging\n").unwrap();

        fs::write(sys_bat.join("type"), "Battery\n").unwrap();
        fs::write(sys_bat.join("status"), "Not charging\n").unwrap();

        assert!(!is_on_battery_in_dir(&dir));

        fs::write(sys_bat.join("status"), "Discharging\n").unwrap();
        assert!(is_on_battery_in_dir(&dir));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_detect_session_runs() {
        // Just verify it never panics and yields a non-empty label.
        assert!(!detect_session().label().is_empty());
    }
}
