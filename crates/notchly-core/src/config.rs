//! Atomic persistent user configuration (`%LOCALAPPDATA%\Notchly\config.json`),
//! local calendar events + RFC 5545 `.ics` importer, and quick notes storage.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::clock::Locale;
use crate::notch::{GlassPreset, NotchPosition, NotchShape};

/// A single local calendar event stored in Notchly (never synced to any cloud).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: u64,
    /// ISO date string `"YYYY-MM-DD"`.
    pub date: String,
    /// Optional 24h time `"HH:MM"`.
    pub time: String,
    pub title: String,
    #[serde(default)]
    pub reminded_10m: bool,
    #[serde(default)]
    pub reminded_now: bool,
}

/// A single lightweight checklist / note entry in the Quick Notes tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickNote {
    pub id: u64,
    pub text: String,
    pub done: bool,
}

/// Fine-grained Liquid Glass material controls exposed in the Glass Studio
/// and applied directly to `al1h3n/liquid-rust` in real time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassMaterialConfig {
    pub use_custom: bool,
    /// Index of refraction / bending intensity (`0.0..=1.2`).
    pub refraction: f32,
    /// Optical glass thickness (`4.0..=44.0`).
    pub depth: f32,
    /// Gaussian frost blur radius (`0.0..=28.0`).
    pub frost: f32,
    /// Chromatic dispersion prism split (`0.0..=1.0`).
    pub dispersion: f32,
    /// Specular rim highlight intensity (`0.0..=1.0`).
    pub specular: f32,
    /// Edge rim glow (`0.0..=0.8`).
    pub rim: f32,
    /// Crisp inner hairline border (`0.0..=0.6`).
    pub hairline: f32,
    /// Optional tint wash strength (`0.0..=0.45`).
    pub tint_strength: f32,
    /// Shadow opacity under the pill/card (`0.0..=0.5`).
    pub shadow_opacity: f32,
}

impl Default for GlassMaterialConfig {
    fn default() -> Self {
        Self::frosted_defaults()
    }
}

impl GlassMaterialConfig {
    pub fn frosted_defaults() -> Self {
        Self {
            use_custom: false,
            refraction: 0.78,
            depth: 22.0,
            frost: 11.0,
            dispersion: 0.28,
            specular: 0.48,
            rim: 0.24,
            hairline: 0.18,
            tint_strength: 0.10,
            shadow_opacity: 0.24,
        }
    }

    pub fn clear_defaults() -> Self {
        Self {
            use_custom: false,
            refraction: 0.86,
            depth: 26.0,
            frost: 3.5,
            dispersion: 0.36,
            specular: 0.56,
            rim: 0.28,
            hairline: 0.20,
            tint_strength: 0.08,
            shadow_opacity: 0.24,
        }
    }
}

/// Persistent user configuration saved atomically to `%LOCALAPPDATA%\Notchly\config.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotchConfig {
    pub version: u32,
    pub island_enabled: bool,
    pub locale: String,
    pub preset: String,
    pub shape: String,
    /// Anchor position along the top edge: `"top_left"`, `"top_center"`, or `"top_right"`.
    pub position: String,
    pub live_glass: bool,
    pub accent_rgb: [u8; 3],
    pub accent_from_wallpaper: bool,
    /// Horizontal width multiplier for the collapsed pill/notch (`0.85..=1.35`).
    pub pill_width_scale: f32,
    pub theme_mode: String,
    pub reduce_motion: bool,
    pub use_24h_clock: bool,
    /// Slides fully out of view when idle; touch top screen edge to reveal (default `false`).
    pub auto_hide: bool,
    pub fullscreen_auto_hide: bool,
    pub expand_on_hover: bool,
    pub startup_with_windows: bool,
    pub advanced_settings: bool,
    pub network_allowed: bool,
    pub show_time: bool,
    pub show_date: bool,
    pub show_media: bool,
    pub show_timer: bool,
    pub bubble_volume_hud: bool,
    pub bubble_lock_keys: bool,
    pub bubble_privacy_dots: bool,
    pub bubble_downloads: bool,
    pub bubble_copied: bool,
    pub bubble_battery: bool,
    pub bubble_reminders: bool,
    pub enabled_tabs: [bool; 8],
    pub glass: GlassMaterialConfig,
    pub calendar_events: Vec<CalendarEvent>,
    pub notes: Vec<QuickNote>,
}

impl Default for NotchConfig {
    fn default() -> Self {
        Self {
            version: 3,
            island_enabled: true,
            locale: "en".to_string(),
            preset: "frosted".to_string(),
            shape: "capsule".to_string(),
            position: "top_center".to_string(),
            live_glass: true,
            accent_rgb: [10, 132, 255], // Apple Blue #0A84FF
            accent_from_wallpaper: false,
            pill_width_scale: 1.0,
            theme_mode: "auto".to_string(),
            reduce_motion: false,
            use_24h_clock: true,
            auto_hide: false,
            fullscreen_auto_hide: true,
            expand_on_hover: false,
            startup_with_windows: false,
            advanced_settings: false,
            network_allowed: false,
            show_time: true,
            show_date: true,
            show_media: true,
            show_timer: true,
            bubble_volume_hud: true,
            bubble_lock_keys: true,
            bubble_privacy_dots: true,
            bubble_downloads: true,
            bubble_copied: true,
            bubble_battery: true,
            bubble_reminders: true,
            enabled_tabs: [true; 8],
            glass: GlassMaterialConfig::default(),
            calendar_events: Vec::new(),
            notes: vec![
                QuickNote {
                    id: 1,
                    text: "Click any note to check it off".to_string(),
                    done: false,
                },
                QuickNote {
                    id: 2,
                    text: "Paste from clipboard with + Paste".to_string(),
                    done: false,
                },
            ],
        }
    }
}

impl NotchConfig {
    pub fn default_path() -> PathBuf {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local).join("Notchly").join("config.json")
        } else {
            PathBuf::from("notchly_config.json")
        }
    }

    pub fn load_default() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Saves atomically (write temp file + rename) so sudden power loss never corrupts config.
    pub fn save_default(&self) -> Result<(), String> {
        self.save_to(&Self::default_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| format!("Failed to write temp config: {e}"))?;
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).map_err(|e| format!("Failed to commit config: {e}"))?;
        Ok(())
    }

    pub fn parsed_locale(&self) -> Locale {
        match self.locale.to_lowercase().as_str() {
            "id" => Locale::Id,
            "zh" | "zh-cn" => Locale::ZhCn,
            "ja" | "jp" => Locale::Ja,
            _ => Locale::En,
        }
    }

    pub fn parsed_preset(&self) -> GlassPreset {
        if self.preset.eq_ignore_ascii_case("clear") {
            GlassPreset::Clear
        } else {
            GlassPreset::Frosted
        }
    }

    pub fn parsed_shape(&self) -> NotchShape {
        if self.shape.eq_ignore_ascii_case("notch") {
            NotchShape::Notch
        } else {
            NotchShape::Capsule
        }
    }

    pub fn set_preset(&mut self, p: GlassPreset) {
        self.preset = match p {
            GlassPreset::Frosted => "frosted".to_string(),
            GlassPreset::Clear => "clear".to_string(),
        };
    }

    pub fn parsed_position(&self) -> NotchPosition {
        NotchPosition::from_str_lossy(&self.position)
    }

    pub fn set_position(&mut self, pos: NotchPosition) {
        self.position = pos.as_str().to_string();
    }

    pub fn set_shape(&mut self, s: NotchShape) {
        self.shape = match s {
            NotchShape::Capsule => "capsule".to_string(),
            NotchShape::Notch => "notch".to_string(),
        };
    }

    pub fn events_for_date(&self, year: i32, month: u32, day: u32) -> Vec<&CalendarEvent> {
        let key = format!("{year:04}-{month:02}-{day:02}");
        let mut list: Vec<&CalendarEvent> = self
            .calendar_events
            .iter()
            .filter(|e| e.date == key)
            .collect();
        list.sort_by(|a, b| a.time.cmp(&b.time));
        list
    }
}

/// Clean-room RFC 5545 `.ics` VEVENT parser (handles folded lines, `DTSTART`, `SUMMARY`).
pub fn parse_ics_events(ics_text: &str, start_id: u64) -> Vec<CalendarEvent> {
    // Unfold RFC 5545 continuation lines (CRLF + space/tab).
    let mut unfolded: Vec<String> = Vec::new();
    for raw_line in ics_text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if (line.starts_with(' ') || line.starts_with('\t')) && !unfolded.is_empty() {
            if let Some(last) = unfolded.last_mut() {
                last.push_str(&line[1..]);
            }
        } else {
            unfolded.push(line.to_string());
        }
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut cur_date = String::new();
    let mut cur_time = String::new();
    let mut cur_title = String::new();
    let mut next_id = start_id;

    for line in unfolded {
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            cur_date.clear();
            cur_time.clear();
            cur_title.clear();
            continue;
        }
        if line.eq_ignore_ascii_case("END:VEVENT") {
            if in_event && !cur_date.is_empty() && !cur_title.is_empty() {
                events.push(CalendarEvent {
                    id: next_id,
                    date: cur_date.clone(),
                    time: if cur_time.is_empty() {
                        "All day".to_string()
                    } else {
                        cur_time.clone()
                    },
                    title: cur_title.clone(),
                    reminded_10m: false,
                    reminded_now: false,
                });
                next_id += 1;
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some((key, val)) = line.split_once(':') {
            let key_base = key.split(';').next().unwrap_or(key).trim();
            if key_base.eq_ignore_ascii_case("SUMMARY") {
                cur_title = val
                    .replace("\\,", ",")
                    .replace("\\;", ";")
                    .replace("\\n", " ")
                    .trim()
                    .to_string();
            } else if key_base.eq_ignore_ascii_case("DTSTART")
                && let Some((d, t)) = parse_ics_datetime(val.trim())
            {
                cur_date = d;
                cur_time = t;
            }
        }
    }

    events
}

fn parse_ics_datetime(val: &str) -> Option<(String, String)> {
    let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return None;
    }
    let y: i32 = digits[0..4].parse().ok()?;
    let m: u32 = digits[4..6].parse().ok()?;
    let d: u32 = digits[6..8].parse().ok()?;
    let _ = NaiveDate::from_ymd_opt(y, m, d)?;
    let date = format!("{y:04}-{m:02}-{d:02}");
    let time = if digits.len() >= 12 {
        let hh: u32 = digits[8..10].parse().ok()?;
        let mm: u32 = digits[10..12].parse().ok()?;
        if hh < 24 && mm < 60 {
            format!("{hh:02}:{mm:02}")
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    Some((date, time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ics_vevents_with_folded_lines_and_all_day() {
        let sample = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;TZID=Asia/Jakarta:20261211T093000\r\nSUMMARY:Morning Stand-up\r\n  with team\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261225\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let parsed = parse_ics_events(sample, 100);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].date, "2026-12-11");
        assert_eq!(parsed[0].time, "09:30");
        assert_eq!(parsed[0].title, "Morning Stand-up with team");
        assert_eq!(parsed[1].date, "2026-12-25");
        assert_eq!(parsed[1].time, "All day");
    }

    #[test]
    fn config_roundtrips_atomically() {
        let mut cfg = NotchConfig {
            live_glass: false,
            ..Default::default()
        };
        cfg.set_shape(NotchShape::Notch);
        let path = std::env::temp_dir().join("notchly_test_config_roundtrip.json");
        cfg.save_to(&path).expect("save config");
        let loaded = NotchConfig::load_from(&path);
        let _ = std::fs::remove_file(&path);
        assert!(!loaded.live_glass);
        assert_eq!(loaded.parsed_shape(), NotchShape::Notch);
    }
}
