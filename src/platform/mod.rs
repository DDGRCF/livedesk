//! Platform abstraction for desktop wallpaper embedding, fullscreen auto-pause,
//! battery detection, and zero-hook cursor polling.

#[cfg(windows)]
mod win32;

/// Try attaching the window behind desktop icons (`WorkerW`).
/// Compatible with both Windows 10 and Windows 11 24H2.
#[cfg(windows)]
pub fn attach_as_wallpaper(window: &winit::window::Window) -> bool {
    win32::attach_as_wallpaper(window)
}

#[cfg(not(windows))]
pub fn attach_as_wallpaper(_window: &winit::window::Window) -> bool {
    false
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

#[cfg(not(windows))]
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
