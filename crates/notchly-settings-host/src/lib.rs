//! On-demand WebView2 Settings & Liquid Glass Studio host (`notchly.exe --settings-ui`).
//!
//! Runs in a completely isolated child process so the 24/7 native Rust Notchly daemon
//! never loads WebView2 at startup and consumes **0 MB** of WebView2 RAM whenever Settings is closed.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::time::Duration;

use notchly_core::{
    DiagnosticsSnapshot, NotchConfig, SettingsAction, SettingsRequest, SettingsResponse,
    SettingsSnapshot,
};
use notchly_platform::{
    MonitorInfo, SETTINGS_WINDOW_TITLE, current_process_ram_mb, extract_wallpaper_theme,
    is_startup_enabled, open_folder_in_explorer, send_settings_request, set_startup_enabled,
};
use serde::Deserialize;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::WindowExtWindows;
use tao::window::WindowBuilder;
use tracing::{info, warn};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use wry::WebViewBuilder;

const INDEX_HTML: &str = include_str!("../../../ui/settings/index.html");
const STYLES_CSS: &str = include_str!("../../../ui/settings/styles.css");
const APP_JS: &str = include_str!("../../../ui/settings/app.js");

#[derive(Debug)]
enum HostEvent {
    IpcReply { id: u64, response_json: String },
    QuitNow,
}

#[derive(Deserialize)]
struct BridgeEnvelope {
    id: u64,
    req: SettingsRequest,
}

/// Builds the single self-contained HTML document (zero local HTTP server, zero network).
fn build_embedded_html() -> String {
    INDEX_HTML
        .replace(
            "<!-- NOTCHLY_STYLES -->",
            &format!("<style>{STYLES_CSS}</style>"),
        )
        .replace(
            "<!-- NOTCHLY_SCRIPT -->",
            &format!("<script>{APP_JS}</script>"),
        )
}

/// Launches the on-demand WebView2 Settings window and exits the process cleanly on close.
pub fn run_settings_window(quit_after_secs: Option<f32>) -> Result<(), String> {
    let event_loop = EventLoopBuilder::<HostEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(SETTINGS_WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(1120.0, 740.0))
        .with_min_inner_size(LogicalSize::new(860.0, 560.0))
        .build(&event_loop)
        .map_err(|e| format!("Failed to create Settings window: {e}"))?;

    // Enable native Windows 11 dark titlebar chrome so the window blends with the dark glass UI.
    enable_dark_titlebar(window.hwnd());

    // Store WebView2 user data under %LOCALAPPDATA%\Notchly\WebView2 so nothing pollutes the exe folder.
    let webview_data_dir = webview_user_data_dir();
    let mut web_ctx = wry::WebContext::new(Some(webview_data_dir));

    let ipc_proxy = proxy.clone();
    let html = build_embedded_html();
    let webview = WebViewBuilder::new_with_web_context(&mut web_ctx)
        .with_html(html)
        .with_ipc_handler(move |msg| {
            let body = msg.body().to_string();
            let reply_proxy = ipc_proxy.clone();
            std::thread::spawn(move || {
                let envelope: BridgeEnvelope = match serde_json::from_str(&body) {
                    Ok(env) => env,
                    Err(e) => {
                        warn!(error = %e, "Malformed Settings bridge message");
                        return;
                    }
                };
                let resp = dispatch_to_daemon_or_fallback(envelope.req);
                let response_json = serde_json::to_string(&resp)
                    .unwrap_or_else(|_| r#"{"type":"error","payload":"Serialize error"}"#.into());
                let _ = reply_proxy.send_event(HostEvent::IpcReply {
                    id: envelope.id,
                    response_json,
                });
            });
        })
        .build(&window)
        .map_err(|e| format!("Failed to initialize WebView2 Settings window: {e}"))?;

    if let Some(secs) = quit_after_secs {
        let quit_proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f32(secs.max(0.2)));
            let _ = quit_proxy.send_event(HostEvent::QuitNow);
        });
    }

    info!("Opened on-demand WebView2 Notchly Settings window");

    let mut webview_opt = Some(webview);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Explicitly drop WebView2 before exit so its child processes tear down immediately.
                let _ = webview_opt.take();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(HostEvent::QuitNow) => {
                let _ = webview_opt.take();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(HostEvent::IpcReply { id, response_json }) => {
                if let Some(wv) = webview_opt.as_ref() {
                    let js = format!(
                        "window.__notchlyResolve && window.__notchlyResolve({id}, {response_json});"
                    );
                    let _ = wv.evaluate_script(&js);
                }
            }
            _ => {}
        }
    });
}

fn dispatch_to_daemon_or_fallback(req: SettingsRequest) -> SettingsResponse {
    match send_settings_request(&req) {
        Ok(resp) => resp,
        Err(_) => handle_standalone_fallback(req),
    }
}

/// Allows opening `notchly.exe --settings-ui` even when the main daemon isn't running yet.
fn handle_standalone_fallback(req: SettingsRequest) -> SettingsResponse {
    match req {
        SettingsRequest::GetSnapshot => {
            let mut cfg = NotchConfig::load_default();
            cfg.startup_with_windows = is_startup_enabled();
            let wp = extract_wallpaper_theme(MonitorInfo::primary());
            SettingsResponse::Snapshot(Box::new(SettingsSnapshot {
                config: cfg,
                diagnostics: DiagnosticsSnapshot {
                    version: env!("CARGO_PKG_VERSION").to_string(),
                    ram_mb: current_process_ram_mb(),
                    cpu_percent: 0.0,
                    gpu_adapter: "Standalone preview (daemon not running)".to_string(),
                    live_glass_active: false,
                    config_path: NotchConfig::default_path().display().to_string(),
                    network_requests: 0,
                    frames_rendered: 0,
                    startup_registered: is_startup_enabled(),
                    monitor_width: 0,
                    monitor_height: 0,
                },
                wallpaper_palette: wp.palette,
                wallpaper_preview_data_url: wp.preview_data_url,
            }))
        }
        SettingsRequest::ApplyConfig(cfg) => match cfg.save_default() {
            Ok(()) => SettingsResponse::Ack {
                ok: true,
                message: Some("Saved to config.json (start Notchly to preview live)".into()),
            },
            Err(e) => SettingsResponse::Error(e),
        },
        SettingsRequest::RunAction(action) => match action {
            SettingsAction::OpenConfigFolder => {
                if let Some(dir) = NotchConfig::default_path().parent() {
                    let _ = std::fs::create_dir_all(dir);
                    open_folder_in_explorer(dir);
                }
                SettingsResponse::Ack {
                    ok: true,
                    message: None,
                }
            }
            SettingsAction::SetStartup(enable) => match set_startup_enabled(enable) {
                Ok(()) => SettingsResponse::Ack {
                    ok: true,
                    message: None,
                },
                Err(e) => SettingsResponse::Error(e),
            },
            SettingsAction::ResetDefaults => {
                let fresh = NotchConfig::default();
                let _ = fresh.save_default();
                SettingsResponse::Ack {
                    ok: true,
                    message: Some("Reset to defaults".into()),
                }
            }
            SettingsAction::ClearCalendarEvents => {
                let mut cfg = NotchConfig::load_default();
                cfg.calendar_events.clear();
                let _ = cfg.save_default();
                SettingsResponse::Ack {
                    ok: true,
                    message: Some("Removed imported calendar events".into()),
                }
            }
            _ => SettingsResponse::Ack {
                ok: true,
                message: Some("Start Notchly daemon for live desktop actions".into()),
            },
        },
    }
}

fn webview_user_data_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Notchly").join("WebView2")
    } else {
        std::env::temp_dir().join("NotchlyWebView2")
    }
}

fn enable_dark_titlebar(hwnd_raw: isize) {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let enabled: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const enabled).cast(),
            size_of::<i32>() as u32,
        );
    }
}
