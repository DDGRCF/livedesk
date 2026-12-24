//! Windows desktop integration using lightweight `windows-sys` bindings.
//! - Dual-mode `WorkerW` detection supporting Windows 10 AND Windows 11 24H2
//! - Graceful fallback to bottommost borderless window if WorkerW layout changes
//! - Fullscreen app/game auto-pause (0% GPU) via SHQueryUserNotificationState + rect check
//! - Battery power check via GetSystemPowerStatus
//! - Non-intrusive `GetCursorPos` polling (zero global mouse hooks)

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SendMessageTimeoutW, SetParent,
    SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, HWND_BOTTOM, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SMTO_NORMAL, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WS_CAPTION, WS_CHILD, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_THICKFRAME,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn hwnd_from_window(window: &winit::window::Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut c_void),
        _ => None,
    }
}

unsafe extern "system" fn enum_find_workerw(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let shell_name = to_wide("SHELLDLL_DefView");
    let worker_name = to_wide("WorkerW");
    let shell = FindWindowExW(hwnd, std::ptr::null_mut(), shell_name.as_ptr(), std::ptr::null());
    if !shell.is_null() {
        let worker = FindWindowExW(
            std::ptr::null_mut(),
            hwnd,
            worker_name.as_ptr(),
            std::ptr::null(),
        );
        if !worker.is_null() {
            *(lparam as *mut HWND) = worker;
            return 0; // stop enumerating
        }
    }
    1
}

/// Find the host window placed directly behind desktop icons.
/// Handles both Windows 10 (top-level sibling WorkerW) and Windows 11 24H2 (Progman child WorkerW).
unsafe fn find_desktop_host() -> Option<HWND> {
    let progman_name = to_wide("Progman");
    let worker_name = to_wide("WorkerW");
    let progman = FindWindowW(progman_name.as_ptr(), std::ptr::null());
    if progman.is_null() {
        return None;
    }

    // Ask Progman to ensure the wallpaper WorkerW layer exists.
    let mut result: usize = 0;
    SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, &mut result);

    // Strategy A (Windows 10 / classic 11): WorkerW sibling right after the window owning SHELLDLL_DefView.
    let mut worker: HWND = std::ptr::null_mut();
    EnumWindows(Some(enum_find_workerw), &mut worker as *mut HWND as LPARAM);
    if !worker.is_null() {
        return Some(worker);
    }

    // Strategy B (Windows 11 24H2+): WorkerW lives directly under Progman.
    let child_worker = FindWindowExW(
        progman,
        std::ptr::null_mut(),
        worker_name.as_ptr(),
        std::ptr::null(),
    );
    if !child_worker.is_null() {
        return Some(child_worker);
    }

    Some(progman)
}

pub fn attach_as_wallpaper(window: &winit::window::Window) -> bool {
    let Some(hwnd) = hwnd_from_window(window) else {
        return false;
    };

    unsafe {
        let Some(host) = find_desktop_host() else {
            log::warn!("未找到桌面 WorkerW 层，退回置底无边框窗口模式");
            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            ex = (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            return false;
        };

        let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        style = (style & !(WS_CAPTION as isize | WS_THICKFRAME as isize | WS_POPUP as isize))
            | WS_CHILD as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);

        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex = (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);

        SetParent(hwnd, host);

        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        SetWindowPos(hwnd, HWND_BOTTOM, vx, vy, vw, vh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        true
    }
}

pub fn should_pause_for_fullscreen() -> bool {
    unsafe {
        let mut state = 0;
        if SHQueryUserNotificationState(&mut state) == 0 {
            if state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE
            {
                return true;
            }
        }

        // Secondary geometric check for borderless fullscreen video/games/IDEs.
        let fg = GetForegroundWindow();
        if fg.is_null() || IsWindowVisible(fg) == 0 {
            return false;
        }
        let progman_name = to_wide("Progman");
        let worker_name = to_wide("WorkerW");
        if fg == FindWindowW(progman_name.as_ptr(), std::ptr::null())
            || fg == FindWindowW(worker_name.as_ptr(), std::ptr::null())
        {
            return false;
        }

        let mut wrect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(fg, &mut wrect) == 0 {
            return false;
        }

        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dwFlags: 0,
        };
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }

        wrect.left <= mi.rcMonitor.left
            && wrect.top <= mi.rcMonitor.top
            && wrect.right >= mi.rcMonitor.right
            && wrect.bottom >= mi.rcMonitor.bottom
    }
}

pub fn is_on_battery() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS {
            ACLineStatus: 1,
            BatteryFlag: 0,
            BatteryLifePercent: 255,
            SystemStatusFlag: 0,
            BatteryLifeTime: u32::MAX,
            BatteryFullLifeTime: u32::MAX,
        };
        if GetSystemPowerStatus(&mut status) != 0 {
            status.ACLineStatus == 0
        } else {
            false
        }
    }
}

pub fn poll_cursor_normalized() -> Option<(f32, f32)> {
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            return None;
        }
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as f32;
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as f32;
        Some(((pt.x as f32 - vx) / vw, (pt.y as f32 - vy) / vh))
    }
}
