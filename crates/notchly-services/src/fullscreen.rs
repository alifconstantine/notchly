//! Fullscreen application auto-hide detector for Windows 11.
//!
//! Combines `SHQueryUserNotificationState` with foreground window geometry and
//! style checks so exclusive/borderless fullscreen games, videos, and
//! presentations hide the Notch while normal maximized desktop windows do not.

use std::mem::size_of;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, IsIconic,
    IsWindowVisible, MONITORINFOF_PRIMARY, WS_CAPTION,
};

const IGNORED_SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TaskListThumbnailWnd",
];

/// Detects whether a fullscreen game, video, or presentation covers the primary monitor.
pub struct FullscreenDetector {
    own_hwnd: isize,
}

impl FullscreenDetector {
    /// Creates a new detector that ignores Notchly's own overlay window (`own_hwnd`).
    pub fn new(own_hwnd: isize) -> Self {
        Self { own_hwnd }
    }

    /// Returns `true` when an active exclusive or borderless fullscreen application
    /// is covering the primary monitor.
    pub fn is_fullscreen_active(&self) -> bool {
        let fg = unsafe { GetForegroundWindow() };

        // Never auto-hide while Notchly itself holds focus.
        if !fg.0.is_null() && (fg.0 as isize) == self.own_hwnd {
            return false;
        }

        // Ignore desktop and shell chrome windows.
        if !fg.0.is_null() && is_ignored_shell_window(fg) {
            return false;
        }

        // 1. Query Windows shell user notification state (exclusive D3D, presentation, busy).
        if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
                return true;
            }
            if state == QUNS_BUSY && !fg.0.is_null() && is_on_primary_monitor(fg) {
                return true;
            }
        }

        // 2. Inspect foreground window rect vs primary monitor bounds for borderless fullscreen apps.
        if fg.0.is_null() {
            return false;
        }
        if !unsafe { IsWindowVisible(fg) }.as_bool() || unsafe { IsIconic(fg) }.as_bool() {
            return false;
        }

        let Some(mi) = primary_monitor_info_for_window(fg) else {
            return false;
        };

        let mut win_rect = RECT::default();
        if unsafe { GetWindowRect(fg, &mut win_rect) }.is_err() {
            return false;
        }

        let style = unsafe { GetWindowLongW(fg, GWL_STYLE) } as u32;
        let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;

        is_fullscreen_geometry(win_rect, mi.rcMonitor, mi.rcWork, has_caption)
    }
}

fn is_ignored_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return false;
    }
    let class_name = String::from_utf16_lossy(&buf[..len as usize]);
    IGNORED_SHELL_CLASSES
        .iter()
        .any(|&ignored| class_name == ignored)
}

fn primary_monitor_info_for_window(hwnd: HWND) -> Option<MONITORINFO> {
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    if hmon.0.is_null() {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        return None;
    }
    if (mi.dwFlags & MONITORINFOF_PRIMARY) == 0 {
        return None;
    }
    Some(mi)
}

fn is_on_primary_monitor(hwnd: HWND) -> bool {
    primary_monitor_info_for_window(hwnd).is_some()
}

/// Pure geometry + style check distinguishing true fullscreen windows from normal maximized windows.
fn is_fullscreen_geometry(win: RECT, mon: RECT, work: RECT, has_caption: bool) -> bool {
    let covers_monitor = win.left <= mon.left
        && win.top <= mon.top
        && win.right >= mon.right
        && win.bottom >= mon.bottom;
    if !covers_monitor {
        return false;
    }

    // Borderless fullscreen (games, browser F11 / video fullscreen): no titlebar caption.
    if !has_caption {
        return true;
    }

    // Exact monitor match while a taskbar is present (rcWork != rcMonitor) indicates
    // a fullscreen UWP/WinUI window covering the taskbar, unlike a normal maximized window
    // whose rect stops at rcWork or extends past mon edges with invisible resize borders.
    let exact_monitor_match = win.left == mon.left
        && win.top == mon.top
        && win.right == mon.right
        && win.bottom == mon.bottom;
    let taskbar_reserves_area = work.left != mon.left
        || work.top != mon.top
        || work.right != mon.right
        || work.bottom != mon.bottom;

    exact_monitor_match && taskbar_reserves_area
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn normal_maximized_window_does_not_trigger_fullscreen() {
        let mon = rect(0, 0, 1920, 1080);
        let work = rect(0, 0, 1920, 1032);
        // Typical Win11 maximized window with invisible 8px DWM resize borders.
        let maximized = rect(-8, -8, 1928, 1040);
        assert!(!is_fullscreen_geometry(maximized, mon, work, true));

        // Maximized window with auto-hidden taskbar still has WS_CAPTION + 8px borders.
        let maximized_autohide = rect(-8, -8, 1928, 1088);
        assert!(!is_fullscreen_geometry(maximized_autohide, mon, mon, true));
    }

    #[test]
    fn borderless_and_uwp_fullscreen_trigger_auto_hide() {
        let mon = rect(0, 0, 1920, 1080);
        let work = rect(0, 0, 1920, 1032);

        // Borderless game or browser F11 fullscreen (no WS_CAPTION).
        assert!(is_fullscreen_geometry(mon, mon, work, false));

        // Fullscreen UWP media player matching monitor bounds exactly over taskbar.
        assert!(is_fullscreen_geometry(mon, mon, work, true));
    }
}
