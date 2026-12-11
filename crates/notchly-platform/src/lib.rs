//! Windows 11 platform integration for Notchly:
//! - DirectComposition transparent per-pixel overlay window (`WS_EX_NOREDIRECTIONBITMAP`)
//! - Zero-lag cross-process click-through & declarative zero-idle Win32 timer loop
//! - Per-Monitor DPI v2 awareness & primary monitor geometry
//! - `IDesktopWallpaper` backdrop cropping + average luminance extraction
//! - Windows 11 Live Glass desktop capture via `Windows.Graphics.Capture` (WGC)

pub mod ipc_pipe;
pub mod live_capture;
pub mod screenshot;
pub mod single_instance;
pub mod startup;
pub mod wallpaper;
pub mod window;

pub use ipc_pipe::{PendingIpcRequest, SettingsPipeServer, send_settings_request};
pub use live_capture::{LiveBackdropCapture, LiveFrame};
pub use screenshot::capture_primary_monitor_with_overlay;
pub use single_instance::SingleInstanceGuard;
pub use startup::{
    SETTINGS_WINDOW_TITLE, current_process_ram_mb, is_startup_enabled,
    launch_or_focus_settings_window, open_folder_in_explorer, set_startup_enabled,
};
pub use wallpaper::{
    BackdropSample, MonitorInfo, WallpaperPosition, WallpaperThemeInfo, extract_wallpaper_theme,
    sample_monitor_backdrop,
};
pub use window::{
    OverlayCallbacks, OverlayEvent, OverlayWindow, TimerSchedule, WM_SETTINGS_IPC, WM_TRAY_ICON,
};
