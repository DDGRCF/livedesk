//! Platform abstraction for desktop wallpaper embedding, fullscreen auto-pause,
//! battery detection, and zero-hook cursor polling.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod wayland_layer;
#[cfg(windows)]
mod win32;

/// Try attaching the window behind desktop icons (`WorkerW` on Windows).
/// On Linux X11 desktop mode is applied before window creation via `prepare_window_attributes`.
#[cfg(windows)]
pub fn attach_as_wallpaper(window: &winit::window::Window) -> bool {
    win32::attach_as_wallpaper(window)
}

#[cfg(not(windows))]
pub fn attach_as_wallpaper(_window: &winit::window::Window) -> bool {
    false
}

/// Apply platform-specific window attributes for desktop wallpaper mode before creating the window.
#[cfg(target_os = "linux")]
pub fn prepare_wallpaper_window_attributes(
    attrs: winit::window::WindowAttributes,
) -> (winit::window::WindowAttributes, bool) {
    linux::prepare_x11_wallpaper_attributes(attrs)
}

#[cfg(not(target_os = "linux"))]
pub fn prepare_wallpaper_window_attributes(
    attrs: winit::window::WindowAttributes,
) -> (winit::window::WindowAttributes, bool) {
    (attrs, false)
}

/// Returns true when a fullscreen game, presentation, or video covers the monitor.
/// Allows dropping GPU usage to 0% automatically.
#[cfg(windows)]
pub fn should_pause_for_fullscreen() -> bool {
    win32::should_pause_for_fullscreen()
}

#[cfg(not(windows))]
pub fn should_pause_for_fullscreen() -> bool {
    false
}

/// Returns true when a laptop is currently running on battery power.
#[cfg(windows)]
pub fn is_on_battery() -> bool {
    win32::is_on_battery()
}

#[cfg(target_os = "linux")]
pub fn is_on_battery() -> bool {
    linux::is_on_battery()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn is_on_battery() -> bool {
    false
}

/// Low-overhead cursor poll (`GetCursorPos` on Windows wallpaper mode, no global mouse hook).
#[cfg(windows)]
pub fn poll_cursor_normalized() -> Option<(f32, f32)> {
    win32::poll_cursor_normalized()
}

#[cfg(not(windows))]
pub fn poll_cursor_normalized() -> Option<(f32, f32)> {
    None
}
