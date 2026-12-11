//! Typed local JSON-RPC IPC protocol between the on-demand WebView2 Settings process
//! (`notchly.exe --settings-ui`) and the 24/7 native Rust Notchly daemon.
//!
//! Transport: Windows local Named Pipe (`\\.\pipe\Notchly.Settings`) — 100% offline,
//! zero TCP sockets, zero telemetry.

use serde::{Deserialize, Serialize};

use crate::config::NotchConfig;

/// Canonical Windows Named Pipe endpoint for live Settings IPC.
pub const SETTINGS_PIPE_NAME: &str = r"\\.\pipe\Notchly.Settings";

/// Live resource & runtime status reported to Settings -> About & Diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticsSnapshot {
    pub version: String,
    pub ram_mb: f32,
    pub cpu_percent: f32,
    pub gpu_adapter: String,
    pub live_glass_active: bool,
    pub config_path: String,
    pub network_requests: u32,
    pub frames_rendered: u64,
    pub startup_registered: bool,
    pub monitor_width: u32,
    pub monitor_height: u32,
}

/// Complete state snapshot sent when Settings opens or refreshes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsSnapshot {
    pub config: NotchConfig,
    pub diagnostics: DiagnosticsSnapshot,
    /// Up to 5 vivid colours extracted from the user's current Windows desktop wallpaper.
    #[serde(default)]
    pub wallpaper_palette: Vec<[u8; 3]>,
    /// Compact base64 JPEG data URL of the user's desktop wallpaper for the Liquid Glass preview card.
    #[serde(default)]
    pub wallpaper_preview_data_url: Option<String>,
}

/// One-click live actions triggered from the Settings UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", content = "arg", rename_all = "snake_case")]
pub enum SettingsAction {
    /// Preview a Smooth-Union Side Bubble (`"caps"`, `"mic"`, `"cam"`, `"download"`, `"copied"`, `"reminder"`, `"volume"`, `"battery"`).
    PreviewBubble(String),
    /// Expand the live Notch to a specific tab index (`0..=7`).
    ExpandTab(u8),
    /// Collapse the live Notch back to pill mode.
    CollapseNotch,
    /// Reset position back to Top Center.
    ResetPosition,
    /// Open `%LOCALAPPDATA%\Notchly\` in Windows File Explorer.
    OpenConfigFolder,
    /// Trigger native `Screenshot with Notchly`.
    TakeScreenshot,
    /// Reset settings to factory defaults.
    ResetDefaults,
    /// Clear imported calendar events.
    ClearCalendarEvents,
    /// Enable/disable per-user `Start with Windows` registry run key.
    SetStartup(bool),
}

/// Request sent from the WebView2 Settings host to the Notchly daemon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum SettingsRequest {
    GetSnapshot,
    ApplyConfig(Box<NotchConfig>),
    RunAction(SettingsAction),
}

/// Response returned from the Notchly daemon to the WebView2 Settings host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum SettingsResponse {
    Snapshot(Box<SettingsSnapshot>),
    Ack { ok: bool, message: Option<String> },
    Error(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_messages_roundtrip_cleanly() {
        let req = SettingsRequest::ApplyConfig(Box::default());
        let json = serde_json::to_string(&req).expect("serialize request");
        let parsed: SettingsRequest = serde_json::from_str(&json).expect("deserialize request");
        assert_eq!(req, parsed);

        let act = SettingsRequest::RunAction(SettingsAction::PreviewBubble("caps".into()));
        let act_json = serde_json::to_string(&act).expect("serialize action");
        let act_parsed: SettingsRequest =
            serde_json::from_str(&act_json).expect("deserialize action");
        assert_eq!(act, act_parsed);

        let resp = SettingsResponse::Snapshot(Box::new(SettingsSnapshot {
            config: NotchConfig::default(),
            diagnostics: DiagnosticsSnapshot {
                version: "0.2.0".into(),
                ram_mb: 34.5,
                cpu_percent: 0.1,
                gpu_adapter: "AMD Radeon(TM) Graphics".into(),
                live_glass_active: true,
                config_path: r"C:\Users\Demo\AppData\Local\Notchly\config.json".into(),
                network_requests: 0,
                frames_rendered: 120,
                startup_registered: false,
                monitor_width: 1920,
                monitor_height: 1080,
            },
            wallpaper_palette: vec![[10, 132, 255], [191, 90, 242]],
            wallpaper_preview_data_url: None,
        }));
        let r_json = serde_json::to_string(&resp).expect("serialize response");
        let r_parsed: SettingsResponse =
            serde_json::from_str(&r_json).expect("deserialize response");
        assert_eq!(resp, r_parsed);
    }
}
