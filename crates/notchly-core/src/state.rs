//! Shared pure-Rust state snapshots produced by `notchly-services` and rendered by `notchly-render`.

use std::sync::Arc;

use chrono::{Datelike, NaiveDate};

use crate::notch::GlassPreset;

/// Decoded square-friendly RGBA8 album artwork thumbnail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtworkImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Snapshot of the active Windows GSMTC media session + WASAPI output audio peak.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaSnapshot {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app_name: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    /// `true` when the player actually publishes timeline/duration metadata to Windows GSMTC.
    pub has_timeline: bool,
    pub can_seek: bool,
    pub artwork: Option<Arc<ArtworkImage>>,
    /// Dominant vivid RGB extracted from album artwork for subtle Apple-style glass tint.
    pub accent_rgb: Option<[u8; 3]>,
    /// Live speaker output peak (`0.0..=1.0`) for equalizer bars.
    pub audio_level: f32,
}

impl MediaSnapshot {
    /// Progress fraction (`0.0..=1.0`) along the track timeline.
    pub fn progress(&self) -> f32 {
        if self.duration_secs > 0.5 {
            (self.position_secs / self.duration_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

/// Snapshot of Windows quick controls & Notchly visual toggles.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlsSnapshot {
    pub volume: f32,
    pub muted: bool,
    /// Display brightness (`0.0..=1.0`), `None` if unsupported on current display.
    pub brightness: Option<f32>,
    pub wifi_on: Option<bool>,
    pub bluetooth_on: Option<bool>,
    pub dark_mode: bool,
    pub keep_awake: bool,
    pub mic_muted: Option<bool>,
    pub live_glass: bool,
    pub preset: GlassPreset,
}

impl Default for ControlsSnapshot {
    fn default() -> Self {
        Self {
            volume: 0.5,
            muted: false,
            brightness: None,
            wifi_on: None,
            bluetooth_on: None,
            dark_mode: true,
            keep_awake: false,
            mic_muted: None,
            live_glass: true,
            preset: GlassPreset::Frosted,
        }
    }
}

/// Laptop battery & power state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatterySnapshot {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
    pub ac_online: bool,
    pub energy_saver: bool,
    pub remaining_secs: Option<u32>,
}

/// Fixed-length history buffer for smooth sparklines in the System tab (`0..=100`).
pub const SPARKLINE_LEN: usize = 24;

/// On-demand Windows system telemetry snapshot (only sampled while System tab is visible).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemSnapshot {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub disk_percent: f32,
    pub disk_free_gb: f32,
    pub net_rx_kbps: f32,
    pub net_tx_kbps: f32,
    pub uptime_secs: u64,
    pub battery: BatterySnapshot,
    pub cpu_history: [u8; SPARKLINE_LEN],
    pub ram_history: [u8; SPARKLINE_LEN],
    pub net_history: [u8; SPARKLINE_LEN],
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            cpu_percent: 0.0,
            ram_percent: 0.0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            disk_percent: 0.0,
            disk_free_gb: 0.0,
            net_rx_kbps: 0.0,
            net_tx_kbps: 0.0,
            uptime_secs: 0,
            battery: BatterySnapshot::default(),
            cpu_history: [0; SPARKLINE_LEN],
            ram_history: [0; SPARKLINE_LEN],
            net_history: [0; SPARKLINE_LEN],
        }
    }
}

/// Timer operating mode inside the Focus tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusMode {
    #[default]
    Focus,
    Countdown,
    Stopwatch,
}

impl FocusMode {
    pub const ALL: [Self; 3] = [Self::Focus, Self::Countdown, Self::Stopwatch];
}

/// Pomodoro / Countdown / Stopwatch state synced between Focus tab and collapsed pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusSnapshot {
    pub mode: FocusMode,
    pub running: bool,
    pub remaining_secs: u32,
    pub total_secs: u32,
    pub elapsed_secs: u32,
    pub completed_blocks: u32,
}

impl Default for FocusSnapshot {
    fn default() -> Self {
        Self {
            mode: FocusMode::Focus,
            running: false,
            remaining_secs: 25 * 60,
            total_secs: 25 * 60,
            elapsed_secs: 0,
            completed_blocks: 0,
        }
    }
}

impl FocusSnapshot {
    pub fn display_secs(&self) -> u32 {
        match self.mode {
            FocusMode::Focus | FocusMode::Countdown => self.remaining_secs,
            FocusMode::Stopwatch => self.elapsed_secs,
        }
    }

    pub fn formatted_display(&self) -> String {
        let secs = self.display_secs();
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }

    /// Backwards-compatible helper used by collapsed pill & tests.
    pub fn formatted_remaining(&self) -> String {
        self.formatted_display()
    }

    pub fn progress(&self) -> f32 {
        match self.mode {
            FocusMode::Focus | FocusMode::Countdown => {
                if self.total_secs == 0 {
                    0.0
                } else {
                    1.0 - (self.remaining_secs as f32 / self.total_secs as f32).clamp(0.0, 1.0)
                }
            }
            FocusMode::Stopwatch => (self.elapsed_secs % 60) as f32 / 60.0,
        }
    }

    pub fn set_mode(&mut self, mode: FocusMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.running = false;
        match mode {
            FocusMode::Focus => {
                self.total_secs = 25 * 60;
                self.remaining_secs = 25 * 60;
            }
            FocusMode::Countdown => {
                self.total_secs = 10 * 60;
                self.remaining_secs = 10 * 60;
            }
            FocusMode::Stopwatch => {
                self.elapsed_secs = 0;
            }
        }
    }

    pub fn adjust_minutes(&mut self, delta_mins: i32) {
        if self.mode == FocusMode::Stopwatch {
            return;
        }
        let cur_mins = (self.total_secs / 60) as i32;
        let next_mins = (cur_mins + delta_mins).clamp(1, 180) as u32;
        self.total_secs = next_mins * 60;
        if !self.running {
            self.remaining_secs = self.total_secs;
        } else {
            self.remaining_secs = self.remaining_secs.min(self.total_secs);
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        match self.mode {
            FocusMode::Focus | FocusMode::Countdown => self.remaining_secs = self.total_secs,
            FocusMode::Stopwatch => self.elapsed_secs = 0,
        }
    }

    /// Advances by 1 second when running; returns `true` when a Focus/Countdown block finishes.
    pub fn tick_one_second(&mut self) -> bool {
        if !self.running {
            return false;
        }
        match self.mode {
            FocusMode::Focus | FocusMode::Countdown => {
                if self.remaining_secs > 0 {
                    self.remaining_secs -= 1;
                }
                if self.remaining_secs == 0 {
                    self.running = false;
                    if self.mode == FocusMode::Focus {
                        self.completed_blocks += 1;
                    }
                    return true;
                }
                false
            }
            FocusMode::Stopwatch => {
                self.elapsed_secs = self.elapsed_secs.saturating_add(1);
                false
            }
        }
    }
}

/// One cell in the 6×7 Calendar month grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarCell {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub in_month: bool,
    pub is_today: bool,
    pub is_selected: bool,
}

/// Interactive month calendar state (pure Rust, zero allocations on render).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarState {
    pub view_year: i32,
    pub view_month: u32,
    pub today_year: i32,
    pub today_month: u32,
    pub today_day: u32,
    pub selected_year: i32,
    pub selected_month: u32,
    pub selected_day: u32,
    pub iso_week: u32,
    pub day_of_year: u32,
}

impl CalendarState {
    pub fn from_date(date: NaiveDate) -> Self {
        Self {
            view_year: date.year(),
            view_month: date.month(),
            today_year: date.year(),
            today_month: date.month(),
            today_day: date.day(),
            selected_year: date.year(),
            selected_month: date.month(),
            selected_day: date.day(),
            iso_week: date.iso_week().week(),
            day_of_year: date.ordinal(),
        }
    }

    pub fn sync_today(&mut self, date: NaiveDate) {
        self.today_year = date.year();
        self.today_month = date.month();
        self.today_day = date.day();
        self.iso_week = date.iso_week().week();
        self.day_of_year = date.ordinal();
    }

    pub fn shift_month(&mut self, delta: i32) {
        let total = self.view_year * 12 + (self.view_month as i32 - 1) + delta;
        self.view_year = total.div_euclid(12);
        self.view_month = (total.rem_euclid(12) + 1) as u32;
    }

    pub fn select_cell(&mut self, cell: CalendarCell) {
        self.selected_year = cell.year;
        self.selected_month = cell.month;
        self.selected_day = cell.day;
        self.view_year = cell.year;
        self.view_month = cell.month;
    }

    /// Generates the 42-cell (6 rows × 7 columns, Sunday-first) month grid.
    pub fn month_grid(&self) -> [CalendarCell; 42] {
        let first = NaiveDate::from_ymd_opt(self.view_year, self.view_month, 1)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid fallback date"));
        let start_offset = first.weekday().num_days_from_sunday() as i64;
        let grid_start = first - chrono::Duration::days(start_offset);

        let mut out = [CalendarCell {
            year: self.view_year,
            month: self.view_month,
            day: 1,
            in_month: false,
            is_today: false,
            is_selected: false,
        }; 42];
        for (i, slot) in out.iter_mut().enumerate() {
            let d = grid_start + chrono::Duration::days(i as i64);
            let y = d.year();
            let m = d.month();
            let day = d.day();
            *slot = CalendarCell {
                year: y,
                month: m,
                day,
                in_month: y == self.view_year && m == self.view_month,
                is_today: y == self.today_year && m == self.today_month && day == self.today_day,
                is_selected: y == self.selected_year
                    && m == self.selected_month
                    && day == self.selected_day,
            };
        }
        out
    }
}

/// One captured text snippet in the Clipboard History tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub id: u64,
    pub text: String,
    pub preview: String,
    pub time_label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub items: Vec<ClipboardEntry>,
}

/// One temporarily parked file in the File Shelf tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfItem {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size_label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShelfSnapshot {
    pub items: Vec<ShelfItem>,
}

/// Available or connected Wi-Fi network from Windows native WLAN API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_percent: u8,
    pub secured: bool,
    pub connected: bool,
    pub has_profile: bool,
}

/// Paired Bluetooth device from Windows native Bluetooth API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub name: String,
    pub address: u64,
    pub connected: bool,
    pub battery_percent: Option<u8>,
    pub kind_label: String,
}

/// Audio playback output endpoint (Speakers, Headphones, HDMI).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Active per-application WASAPI audio session for the Volume Mixer.
#[derive(Clone, Debug, PartialEq)]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

/// Active privacy indicator state (Windows ConsentStore — zero recording).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyState {
    pub mic_app: Option<String>,
    pub cam_app: Option<String>,
}

/// Sub-view inside the Controls tab (Main 8-tile grid or interactive Apple-style detail sheet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlsSubView {
    #[default]
    Main,
    Wifi,
    Bluetooth,
    AudioMixer,
}

/// Transient liquid Side Bubble detached beside the collapsed pill via `liquid-rust` smooth-union!
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SideBubbleKind {
    CapsLock(bool),
    NumLock(bool),
    PrivacyMic(String),
    PrivacyCam(String),
    Copied,
    Download(String),
    Bluetooth {
        name: String,
        connected: bool,
        battery: Option<u8>,
    },
    Reminder(String),
    Info(String),
}

/// Short transient Live Activity HUD shown in the collapsed pill when hardware state changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Volume { percent: u8, muted: bool },
    Brightness { percent: u8 },
    Battery { percent: u8, charging: bool },
    Info { label: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_grid_places_today_and_shifts_months_cleanly() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let mut cal = CalendarState::from_date(d);
        let grid = cal.month_grid();
        let today_cells: Vec<_> = grid.iter().filter(|c| c.is_today).collect();
        assert_eq!(today_cells.len(), 1);
        assert_eq!(today_cells[0].day, 11);
        assert!(today_cells[0].in_month);

        cal.shift_month(1);
        assert_eq!((cal.view_year, cal.view_month), (2027, 1));
        cal.shift_month(-2);
        assert_eq!((cal.view_year, cal.view_month), (2026, 11));
    }

    #[test]
    fn focus_modes_and_tick_completion_work() {
        let mut f = FocusSnapshot::default();
        assert_eq!(f.formatted_display(), "25:00");
        f.adjust_minutes(-5);
        assert_eq!(f.formatted_display(), "20:00");

        f.remaining_secs = 1;
        f.running = true;
        assert!(f.tick_one_second());
        assert!(!f.running);
        assert_eq!(f.completed_blocks, 1);

        f.set_mode(FocusMode::Stopwatch);
        f.running = true;
        assert!(!f.tick_one_second());
        assert_eq!(f.elapsed_secs, 1);
        assert_eq!(f.formatted_display(), "00:01");
    }
}
