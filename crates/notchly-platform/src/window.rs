//! Windows 11 transparent topmost DirectComposition overlay window (`WS_EX_NOREDIRECTIONBITMAP`)
//! with zero-lag cross-process click-through and a zero-idle Win32 event loop.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::num::NonZeroIsize;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use notchly_core::{NotchPosition, RectF};
use tracing::{debug, info, warn};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::{
    GetThreadDesktop, GetUserObjectInformationW, UOI_NAME,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWL_EXSTYLE,
    GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW, HTCLIENT, HTNOWHERE, HWND_TOPMOST,
    IDC_ARROW, KillTimer, LoadCursorW, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage,
    RegisterClassExW, SPI_SETDESKWALLPAPER, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOW_EX_STYLE, WM_ACTIVATE, WM_CAPTURECHANGED,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::wallpaper::MonitorInfo;

/// Custom Win32 callback message (`WM_APP + 1`) reserved for the Windows system tray icon.
pub const WM_TRAY_ICON: u32 = 0x8000 + 1;
/// Custom Win32 callback message (`WM_APP + 2`) posted when a live Settings IPC request arrives.
pub const WM_SETTINGS_IPC: u32 = 0x8000 + 2;

const WM_MOUSELEAVE: u32 = 0x02A3;

const TIMER_CLOCK: usize = 2;
const TIMER_LIVE: usize = 3;
const TIMER_SERVICE: usize = 4;
const TIMER_HOVER_POLL: usize = 5;

const HOVER_POLL_MS: u32 = 30;
const DEFAULT_SERVICE_INTERVAL_MS: u32 = 1000;

/// Declarative timer schedule returned by `OverlayCallbacks` to keep idle GPU/CPU usage near zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerSchedule {
    /// `true` while springs are actively moving (drives the zero-idle VSync animation loop).
    pub animating: bool,
    /// Optional fast tick (e.g., 33 ms for Live Glass WGC / 50 ms for audio equalizer). `None` at idle!
    pub live_ms: Option<u32>,
    /// Next clock/service wakeup in milliseconds.
    pub next_clock_ms: u32,
}

impl TimerSchedule {
    /// Idle schedule with no animation or live polling; sleeps until `next_clock_ms`.
    pub const fn idle(next_clock_ms: u32) -> Self {
        Self {
            animating: false,
            live_ms: None,
            next_clock_ms,
        }
    }

    /// Active VSync animation schedule with optional live polling interval.
    pub const fn animating(live_ms: Option<u32>, next_clock_ms: u32) -> Self {
        Self {
            animating: true,
            live_ms,
            next_clock_ms,
        }
    }
}

impl Default for TimerSchedule {
    fn default() -> Self {
        Self::idle(1000)
    }
}

/// High-level events dispatched from the Win32 overlay window into the application controller.
#[derive(Clone, Debug)]
pub enum OverlayEvent {
    PointerMove {
        x: f32,
        y: f32,
    },
    PointerLeave,
    LeftDown {
        x: f32,
        y: f32,
    },
    LeftUp {
        x: f32,
        y: f32,
    },
    RightUp {
        x: f32,
        y: f32,
    },
    ScrollWheel {
        delta: i16,
    },
    EscapePressed,
    FocusLost,
    AnimationTick,
    ClockTick,
    LiveTick,
    ServiceTick,
    SettingsIpc,
    /// Fired when the cursor touches or leaves the top monitor edge while Auto-Hide is active.
    TopEdgePeek(bool),
    TrayMessage {
        lparam: isize,
    },
    WallpaperChanged,
    DisplayChanged,
    FilesDropped(Vec<PathBuf>),
}

/// Callback interface invoked by `OverlayWindow::run` (zero GPU work when idle).
pub trait OverlayCallbacks {
    /// Current interactive pill/card bounds in logical points (used for click-through toggling & hit-testing).
    fn hit_rect(&self) -> RectF;
    /// Handles a platform event and returns whether a redraw is needed plus the desired timer schedule.
    fn on_event(&mut self, event: OverlayEvent, window: &OverlayWindow) -> (bool, TimerSchedule);
    /// Renders one frame to the DirectComposition swapchain and returns the desired timer schedule.
    fn render(&mut self, window: &OverlayWindow) -> TimerSchedule;
    /// Returns `true` when the app requests clean exit.
    fn should_quit(&self) -> bool;
}

struct WindowState {
    callbacks: Box<dyn OverlayCallbacks>,
    tracking_leave: bool,
    pointer_inside: bool,
    is_click_through: bool,
    dragging: bool,
    prev_mouse_down: bool,
    animating: bool,
    live_timer_ms: Option<u32>,
    clock_deadline: Option<Instant>,
    scale: f32,
    window_handle: Option<Rc<OverlayWindowInner>>,
}

struct OverlayWindowInner {
    hwnd: HWND,
    hinstance: HINSTANCE,
    monitor: MonitorInfo,
    win_x_in_mon: Cell<i32>,
    win_y_in_mon: i32,
    screen_x: Cell<i32>,
    screen_y: i32,
    phys_width: u32,
    phys_height: u32,
    scale: f32,
    visible: Cell<bool>,
    service_interval_ms: Cell<Option<u32>>,
}

/// Transparent Windows 11 topmost overlay window configured for zero-copy DirectComposition (`DxgiFromVisual`).
#[derive(Clone)]
pub struct OverlayWindow {
    inner: Rc<OverlayWindowInner>,
}

impl OverlayWindow {
    /// Initializes COM + Per-Monitor DPI v2 and creates a centered top-edge DirectComposition overlay HWND.
    pub fn create(logical_width: f32, logical_height: f32) -> Result<Self, String> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

            let monitor = MonitorInfo::primary();
            let scale = monitor.scale;
            let phys_width = (logical_width * scale).round().max(1.0) as u32;
            let phys_height = (logical_height * scale).round().max(1.0) as u32;
            let win_x_in_mon = (monitor.width as i32 - phys_width as i32) / 2;
            let win_y_in_mon = 0;
            let screen_x = monitor.left + win_x_in_mon;
            let screen_y = monitor.top + win_y_in_mon;

            let hinstance: HINSTANCE = GetModuleHandleW(None)
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?
                .into();
            let class_name: PCWSTR = w!("NotchlyOverlayWindowClass");

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            // Start with WS_EX_LAYERED | WS_EX_TRANSPARENT ON so Windows routes all clicks & scroll
            // wheel events outside the visible pill straight through to apps underneath (Terminal, Settings, etc.).
            let ex_style: WINDOW_EX_STYLE = WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name,
                w!("Notchly"),
                WS_POPUP | WS_VISIBLE,
                screen_x,
                screen_y,
                phys_width as i32,
                phys_height as i32,
                None,
                None,
                Some(hinstance),
                None,
            )
            .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

            if (hwnd.0 as isize) == 0 {
                return Err("CreateWindowExW returned null HWND".to_string());
            }

            // Enable Explorer file drag-and-drop onto the overlay (for the Shelf tab).
            DragAcceptFiles(hwnd, true);

            let actual_dpi = GetDpiForWindow(hwnd);
            let final_scale = if actual_dpi >= 96 {
                actual_dpi as f32 / 96.0
            } else {
                scale
            };

            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                screen_x,
                screen_y,
                phys_width as i32,
                phys_height as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            let desktop_name = current_desktop_name();
            if !desktop_name.eq_ignore_ascii_case("Default") {
                warn!(
                    desktop = %desktop_name,
                    "Running on a non-default/isolated Windows desktop! Overlay will NOT be visible on your main screen — launch notchly.exe from File Explorer, Win+R, or a normal Windows Terminal."
                );
            }

            info!(
                phys_width,
                phys_height,
                scale = final_scale,
                screen_x,
                screen_y,
                desktop = %desktop_name,
                "Created Windows 11 topmost DirectComposition overlay window"
            );

            Ok(Self {
                inner: Rc::new(OverlayWindowInner {
                    hwnd,
                    hinstance,
                    monitor,
                    win_x_in_mon: Cell::new(win_x_in_mon),
                    win_y_in_mon,
                    screen_x: Cell::new(screen_x),
                    screen_y,
                    phys_width,
                    phys_height,
                    scale: final_scale,
                    visible: Cell::new(true),
                    service_interval_ms: Cell::new(Some(DEFAULT_SERVICE_INTERVAL_MS)),
                }),
            })
        }
    }

    /// Raw non-zero HWND handle for DirectComposition / `raw-window-handle` / `wgpu` surface creation.
    pub fn raw_hwnd(&self) -> NonZeroIsize {
        NonZeroIsize::new(self.inner.hwnd.0 as isize).expect("OverlayWindow HWND is non-zero")
    }

    /// Optional raw non-zero HINSTANCE handle for `Win32WindowHandle`.
    pub fn raw_hinstance(&self) -> Option<NonZeroIsize> {
        NonZeroIsize::new(self.inner.hinstance.0 as isize)
    }

    /// Raw `isize` HWND value (convenient for Win32 system tray icon attachment).
    pub fn hwnd_raw(&self) -> isize {
        self.inner.hwnd.0 as isize
    }

    /// Excludes (or re-includes) the overlay window from screen capture (`WDA_EXCLUDEFROMCAPTURE` / `WDA_NONE`).
    ///
    /// Enabling this when Live Glass WGC is active prevents feedback loops where the Notch captures itself.
    pub fn set_exclude_from_capture(&self, exclude: bool) {
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe {
            if let Err(e) = SetWindowDisplayAffinity(self.inner.hwnd, affinity) {
                warn!(exclude, error = %e, "SetWindowDisplayAffinity failed");
            }
        }
    }

    /// Shows or hides the overlay window without stealing focus (used for Fullscreen Auto-Hide).
    pub fn set_visible(&self, visible: bool) {
        if self.inner.visible.get() == visible {
            return;
        }
        self.inner.visible.set(visible);
        unsafe {
            if visible {
                let _ = ShowWindow(self.inner.hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    self.inner.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(self.inner.hwnd, SW_HIDE);
            }
        }
    }

    /// Returns whether the overlay window is currently shown.
    pub fn is_visible(&self) -> bool {
        self.inner.visible.get()
    }

    /// Configures or pauses the periodic `OverlayEvent::ServiceTick` timer (default: `Some(1000)` ms).
    pub fn set_service_timer(&self, interval_ms: Option<u32>) {
        let normalized = interval_ms.map(|ms| ms.max(100));
        if self.inner.service_interval_ms.get() == normalized {
            return;
        }
        self.inner.service_interval_ms.set(normalized);
        unsafe {
            match normalized {
                Some(ms) => {
                    let _ = SetTimer(Some(self.inner.hwnd), TIMER_SERVICE, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.inner.hwnd), TIMER_SERVICE);
                }
            }
        }
    }

    pub fn physical_size(&self) -> (u32, u32) {
        (self.inner.phys_width, self.inner.phys_height)
    }

    pub fn scale_factor(&self) -> f32 {
        self.inner.scale
    }

    pub fn monitor(&self) -> MonitorInfo {
        self.inner.monitor
    }

    pub fn offset_in_monitor(&self) -> (i32, i32) {
        (self.inner.win_x_in_mon.get(), self.inner.win_y_in_mon)
    }

    pub fn screen_position(&self) -> (i32, i32) {
        (self.inner.screen_x.get(), self.inner.screen_y)
    }

    /// Anchors the overlay window cleanly to `TopLeft`, `TopCenter`, or `TopRight` of the primary monitor.
    pub fn set_anchor_position(&self, position: NotchPosition) {
        let mon_w = self.inner.monitor.width as i32;
        let phys_w = self.inner.phys_width as i32;
        let target_in_mon = match position {
            NotchPosition::TopLeft => 0,
            NotchPosition::TopCenter => ((mon_w - phys_w) / 2).max(0),
            NotchPosition::TopRight => (mon_w - phys_w).max(0),
        };
        let final_screen_x = self.inner.monitor.left + target_in_mon;
        if final_screen_x != self.inner.screen_x.get() {
            self.inner.win_x_in_mon.set(target_in_mon);
            self.inner.screen_x.set(final_screen_x);
            unsafe {
                let _ = SetWindowPos(
                    self.inner.hwnd,
                    Some(HWND_TOPMOST),
                    final_screen_x,
                    self.inner.screen_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// Moves the overlay window horizontally by `x_offset_pt` from the monitor's horizontal center,
    /// clamping strictly within monitor bounds and snapping to exact center within ±14 pt.
    pub fn set_x_offset_pt(&self, x_offset_pt: f32) -> f32 {
        let snapped_pt = if x_offset_pt.abs() <= 14.0 {
            0.0
        } else {
            x_offset_pt
        };
        let mon_w = self.inner.monitor.width as i32;
        let phys_w = self.inner.phys_width as i32;
        let center_x = (mon_w - phys_w) / 2;
        let offset_px = (snapped_pt * self.inner.scale).round() as i32;
        let clamped_in_mon = (center_x + offset_px).clamp(0, (mon_w - phys_w).max(0));
        let final_screen_x = self.inner.monitor.left + clamped_in_mon;

        if final_screen_x != self.inner.screen_x.get() {
            self.inner.win_x_in_mon.set(clamped_in_mon);
            self.inner.screen_x.set(final_screen_x);
            unsafe {
                let _ = SetWindowPos(
                    self.inner.hwnd,
                    Some(HWND_TOPMOST),
                    final_screen_x,
                    self.inner.screen_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        (clamped_in_mon - center_x) as f32 / self.inner.scale
    }

    /// Enters the zero-idle hybrid VSync message loop until `callbacks.should_quit()` or `WM_QUIT`.
    pub fn run(self, callbacks: Box<dyn OverlayCallbacks>) {
        let state = Box::new(RefCell::new(WindowState {
            callbacks,
            tracking_leave: false,
            pointer_inside: false,
            is_click_through: true,
            dragging: false,
            prev_mouse_down: false,
            animating: false,
            live_timer_ms: None,
            clock_deadline: None,
            scale: self.inner.scale,
            window_handle: Some(self.inner.clone()),
        }));
        let state_ptr = Box::into_raw(state);

        unsafe {
            SetWindowLongPtrW(self.inner.hwnd, GWLP_USERDATA, state_ptr as isize);

            // Start the lightweight 30 ms hover/click-through tracker and optional service timer.
            let _ = SetTimer(Some(self.inner.hwnd), TIMER_HOVER_POLL, HOVER_POLL_MS, None);
            if let Some(ms) = self.inner.service_interval_ms.get() {
                let _ = SetTimer(Some(self.inner.hwnd), TIMER_SERVICE, ms, None);
            }

            // Render initial frame & apply initial timer schedule.
            {
                let mut st = (*state_ptr).borrow_mut();
                let initial_schedule = st.callbacks.render(&self);
                apply_timer_schedule(self.inner.hwnd, &mut st, initial_schedule, true);
            }

            let mut msg = MSG::default();
            loop {
                let (is_animating, should_quit) = {
                    let st = (*state_ptr).borrow();
                    (st.animating, st.callbacks.should_quit())
                };
                if should_quit {
                    break;
                }

                if !is_animating {
                    // Idle: block in the OS kernel with 0.0% CPU and 0.0% GPU until a message arrives.
                    let status = GetMessageW(&mut msg, None, 0, 0);
                    if status.0 <= 0 {
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                } else {
                    // Animating: drain all pending Win32 messages first so clicks/hover/drag are never starved.
                    let mut got_quit = false;
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        if msg.message == WM_QUIT {
                            got_quit = true;
                            break;
                        }
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if got_quit {
                        break;
                    }

                    // Render one frame paced directly by DX12 DirectComposition AutoVsync (60/120/144 Hz).
                    let frame_start = Instant::now();
                    let rendered = {
                        let mut st = (*state_ptr).borrow_mut();
                        if st.callbacks.should_quit() {
                            break;
                        }
                        if st.animating {
                            let schedule = st.callbacks.render(&self);
                            apply_timer_schedule(self.inner.hwnd, &mut st, schedule, true);
                            true
                        } else {
                            false
                        }
                    };

                    // Safety guard: if Present did not block on VSync (headless/suboptimal/software fallback),
                    // sleep briefly so the animation loop can never busy-spin a CPU core.
                    if rendered && frame_start.elapsed() < Duration::from_millis(2) {
                        std::thread::sleep(Duration::from_millis(6));
                    }
                }
            }

            let _ = KillTimer(Some(self.inner.hwnd), TIMER_CLOCK);
            let _ = KillTimer(Some(self.inner.hwnd), TIMER_LIVE);
            let _ = KillTimer(Some(self.inner.hwnd), TIMER_SERVICE);
            let _ = KillTimer(Some(self.inner.hwnd), TIMER_HOVER_POLL);

            SetWindowLongPtrW(self.inner.hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(state_ptr));
        }
    }
}

unsafe fn current_desktop_name() -> String {
    unsafe {
        let Ok(hdesk) = GetThreadDesktop(GetCurrentThreadId()) else {
            return "Unknown".to_string();
        };
        let mut buf = [0u16; 128];
        let mut needed = 0u32;
        if GetUserObjectInformationW(
            HANDLE(hdesk.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast()),
            (buf.len() * 2) as u32,
            Some(&mut needed),
        )
        .is_ok()
        {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len])
        } else {
            "Unknown".to_string()
        }
    }
}

unsafe fn set_click_through(hwnd: HWND, click_through: bool) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // Pairing WS_EX_LAYERED | WS_EX_TRANSPARENT alongside WS_EX_NOREDIRECTIONBITMAP is required
        // on Windows 11 so mouse clicks and wheel scroll pass cleanly through to other processes!
        let flags = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
        let new_style = if click_through {
            style | flags
        } else {
            style & !flags
        };
        if new_style != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

#[inline]
const fn next_animating_state(current: bool, schedule_animating: bool, allow_stop: bool) -> bool {
    if schedule_animating {
        true
    } else if allow_stop {
        false
    } else {
        current
    }
}

unsafe fn apply_timer_schedule(
    hwnd: HWND,
    state: &mut WindowState,
    schedule: TimerSchedule,
    allow_stop_anim: bool,
) {
    unsafe {
        // 1. VSync animation state: non-rendering events may start animation,
        //    but only `render()` (which steps spring physics) may clear it back to idle.
        state.animating =
            next_animating_state(state.animating, schedule.animating, allow_stop_anim);

        // 2. Optional Live Glass / audio visualizer poll timer (only updated on interval change).
        let desired_live = schedule.live_ms.map(|ms| ms.max(16));
        if desired_live != state.live_timer_ms {
            match desired_live {
                Some(ms) => {
                    let _ = SetTimer(Some(hwnd), TIMER_LIVE, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(hwnd), TIMER_LIVE);
                }
            }
            state.live_timer_ms = desired_live;
        }

        // 3. One-shot clock timer (only armed/shortened so fast animation ticks never starve it).
        let delay_ms = schedule.next_clock_ms.max(50);
        let desired_deadline = Instant::now() + Duration::from_millis(delay_ms as u64);
        let should_arm_clock = match state.clock_deadline {
            None => true,
            Some(current) => desired_deadline + Duration::from_millis(50) < current,
        };
        if should_arm_clock {
            let _ = SetTimer(Some(hwnd), TIMER_CLOCK, delay_ms, None);
            state.clock_deadline = Some(desired_deadline);
        }
    }
}

unsafe fn extract_dropped_files(hdrop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        let mut paths = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let len = DragQueryFileW(hdrop, idx, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let written = DragQueryFileW(hdrop, idx, Some(&mut buf));
            if written > 0 {
                let os_str = OsString::from_wide(&buf[..written as usize]);
                paths.push(PathBuf::from(os_str));
            }
        }
        paths
    }
}

fn lparam_to_logical(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let raw = lparam.0 as u32;
    let x = (raw & 0xFFFF) as i16 as f32 / scale;
    let y = ((raw >> 16) & 0xFFFF) as i16 as f32 / scale;
    (x, y)
}

unsafe fn handle_hover_poll(hwnd: HWND, state: &mut WindowState, window: &OverlayWindow) {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return;
        }

        let mon = window.inner.monitor;
        let sx = window.inner.screen_x.get();
        let sy = window.inner.screen_y;
        let pw = window.inner.phys_width as i32;
        let at_top_edge = pt.y <= mon.top + 3 && pt.x >= sx && pt.x <= sx + pw;

        if !window.is_visible() {
            if !state.is_click_through {
                set_click_through(hwnd, true);
                state.is_click_through = true;
            }
            state.pointer_inside = false;
            state.dragging = false;
            state.tracking_leave = false;
            if at_top_edge {
                dispatch_event(hwnd, state, window, OverlayEvent::TopEdgePeek(true));
            }
            return;
        }

        let lx = (pt.x - sx) as f32 / state.scale;
        let ly = (pt.y - sy) as f32 / state.scale;
        let inside = state.callbacks.hit_rect().contains(lx, ly);

        if at_top_edge {
            dispatch_event(hwnd, state, window, OverlayEvent::TopEdgePeek(true));
        } else if !inside {
            dispatch_event(hwnd, state, window, OverlayEvent::TopEdgePeek(false));
        }

        let lbtn_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
        let rbtn_down = (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
        if !lbtn_down && state.dragging {
            state.dragging = false;
        }
        let any_btn_down = lbtn_down || rbtn_down;
        let clicked_outside = any_btn_down && !state.prev_mouse_down && !inside && !state.dragging;
        state.prev_mouse_down = any_btn_down;

        if inside {
            if state.is_click_through {
                set_click_through(hwnd, false);
                state.is_click_through = false;
                state.pointer_inside = true;
                dispatch_event(
                    hwnd,
                    state,
                    window,
                    OverlayEvent::PointerMove { x: lx, y: ly },
                );
            }
        } else if !state.dragging && !state.is_click_through {
            set_click_through(hwnd, true);
            state.is_click_through = true;
            if state.pointer_inside {
                state.pointer_inside = false;
                state.tracking_leave = false;
                dispatch_event(hwnd, state, window, OverlayEvent::PointerLeave);
            }
        }

        if clicked_outside {
            dispatch_event(hwnd, state, window, OverlayEvent::FocusLost);
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<WindowState>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        // Guard against Win32 re-entrancy (e.g., modal TrackPopupMenu opened inside TrayMessage).
        let Ok(mut state) = (*ptr).try_borrow_mut() else {
            if msg == WM_NCHITTEST {
                return LRESULT(HTNOWHERE as isize);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };

        let Some(inner) = state.window_handle.clone() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        let window = OverlayWindow { inner };

        match msg {
            WM_NCHITTEST => {
                if !window.is_visible() || state.is_click_through {
                    return LRESULT(HTNOWHERE as isize);
                }
                let raw = lparam.0 as u32;
                let mut pt = POINT {
                    x: (raw & 0xFFFF) as i16 as i32,
                    y: ((raw >> 16) & 0xFFFF) as i16 as i32,
                };
                let _ = ScreenToClient(hwnd, &mut pt);
                let lx = pt.x as f32 / state.scale;
                let ly = pt.y as f32 / state.scale;
                if state.dragging || state.callbacks.hit_rect().contains(lx, ly) {
                    return LRESULT(HTCLIENT as isize);
                }
                return LRESULT(HTNOWHERE as isize);
            }
            WM_MOUSEMOVE => {
                state.pointer_inside = true;
                if !state.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    state.tracking_leave = true;
                }
                let (x, y) = lparam_to_logical(lparam, state.scale);
                dispatch_event(
                    hwnd,
                    &mut state,
                    &window,
                    OverlayEvent::PointerMove { x, y },
                );
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                state.tracking_leave = false;
                if !state.dragging {
                    if !state.is_click_through {
                        set_click_through(hwnd, true);
                        state.is_click_through = true;
                    }
                    if state.pointer_inside {
                        state.pointer_inside = false;
                        dispatch_event(hwnd, &mut state, &window, OverlayEvent::PointerLeave);
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                state.dragging = true;
                let _ = SetCapture(hwnd);
                let (x, y) = lparam_to_logical(lparam, state.scale);
                dispatch_event(hwnd, &mut state, &window, OverlayEvent::LeftDown { x, y });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                state.dragging = false;
                let _ = ReleaseCapture();
                let (x, y) = lparam_to_logical(lparam, state.scale);
                dispatch_event(hwnd, &mut state, &window, OverlayEvent::LeftUp { x, y });
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                state.dragging = false;
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let (x, y) = lparam_to_logical(lparam, state.scale);
                dispatch_event(hwnd, &mut state, &window, OverlayEvent::RightUp { x, y });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                dispatch_event(
                    hwnd,
                    &mut state,
                    &window,
                    OverlayEvent::ScrollWheel { delta },
                );
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                if wparam.0 as u16 == VK_ESCAPE.0 {
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::EscapePressed);
                    return LRESULT(0);
                }
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) == 0 {
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::FocusLost);
                }
            }
            WM_SETTINGS_IPC => {
                dispatch_event(hwnd, &mut state, &window, OverlayEvent::SettingsIpc);
                return LRESULT(0);
            }
            WM_TRAY_ICON => {
                dispatch_event(
                    hwnd,
                    &mut state,
                    &window,
                    OverlayEvent::TrayMessage { lparam: lparam.0 },
                );
                return LRESULT(0);
            }
            WM_TIMER => {
                let id = wparam.0;
                if id == TIMER_CLOCK {
                    let _ = KillTimer(Some(hwnd), TIMER_CLOCK);
                    state.clock_deadline = None;
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::ClockTick);
                } else if id == TIMER_LIVE {
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::LiveTick);
                } else if id == TIMER_SERVICE {
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::ServiceTick);
                } else if id == TIMER_HOVER_POLL {
                    handle_hover_poll(hwnd, &mut state, &window);
                }
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut core::ffi::c_void);
                let paths = extract_dropped_files(hdrop);
                DragFinish(hdrop);
                if !paths.is_empty() {
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::FilesDropped(paths));
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                if wparam.0 as u32 == SPI_SETDESKWALLPAPER.0 {
                    debug!("WM_SETTINGCHANGE: wallpaper updated");
                    dispatch_event(hwnd, &mut state, &window, OverlayEvent::WallpaperChanged);
                }
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                dispatch_event(hwnd, &mut state, &window, OverlayEvent::DisplayChanged);
            }
            _ => {}
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe fn dispatch_event(
    hwnd: HWND,
    state: &mut WindowState,
    window: &OverlayWindow,
    event: OverlayEvent,
) {
    let (needs_render, mut schedule) = state.callbacks.on_event(event, window);
    if state.callbacks.should_quit() {
        unsafe { PostQuitMessage(0) };
        return;
    }

    // If we are already in the VSync animation loop (draining PeekMessageW), coalesce redraws
    // into the VSync-aligned render right after the message drain instead of blocking mid-drain.
    let mut rendered = false;
    if needs_render && !state.animating {
        schedule = state.callbacks.render(window);
        rendered = true;
    }
    unsafe { apply_timer_schedule(hwnd, state, schedule, rendered) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_render_events_never_clear_active_animation() {
        // Active animation must survive non-render events reporting animating=false.
        assert!(next_animating_state(true, false, false));
        // Only an authoritative render() result may transition animating back to false.
        assert!(!next_animating_state(true, false, true));
        // Any event requesting animation starts the VSync loop.
        assert!(next_animating_state(false, true, false));
        assert!(next_animating_state(true, true, true));
        // Idle stays idle.
        assert!(!next_animating_state(false, false, false));
        assert!(!next_animating_state(false, false, true));
    }
}
