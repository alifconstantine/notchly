//! Impeccable Apple HIG 2D UI & `cosmic-text` rasterizer for Notchly's 7-tab WinOrbit-inspired
//! Liquid Glass Dynamic Island (independent cached collapsed & expanded textures = 0 ms CPU during springs!).

use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use notchly_core::{
    AppAudioSession, ArtworkImage, AudioOutputDevice, BluetoothDevice, CalendarEvent,
    CalendarState, ClipboardSnapshot, ClockSnapshot, CollapsedMode, ControlsSnapshot,
    ControlsSubView, DEFAULT_ACCENT, FocusMode, FocusSnapshot, GlassPreset, InkPalette, Locale,
    MediaSnapshot, NotchMetrics, NotchShape, NotchTab, QuickNote, RectF, Rgba8, ShelfSnapshot,
    SideBubbleKind, SystemSnapshot, ToastKind, WifiNetwork, clock,
};

use crate::lucide::{LucideCache, LucideIcon};

/// State snapshot for the cached **collapsed pill** UI texture (including Smooth-Union Side Bubble).
#[derive(Clone, Debug, PartialEq)]
pub struct CollapsedUiModel {
    pub target_pill: RectF,
    pub mode: CollapsedMode,
    pub clock: ClockSnapshot,
    pub media: MediaSnapshot,
    pub focus: FocusSnapshot,
    pub toast: Option<ToastKind>,
    pub side_bubble: Option<(RectF, SideBubbleKind)>,
    pub locale: Locale,
    pub ink: InkPalette,
    pub accent: Rgba8,
    pub show_time: bool,
    pub show_date: bool,
    pub eq_phase: u32,
}

/// Interactive hover target inside the expanded 8-tab Dynamic Island.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HoverItem {
    #[default]
    None,
    Tab(usize),
    SettingsBtn,
    PinBtn,
    GlassBtn,
    CollapseBtn,
    MediaBack10,
    MediaPrev,
    MediaPlay,
    MediaNext,
    MediaFwd10,
    ControlTile(usize),
    ControlWifiPicker,
    ControlBtPicker,
    ControlMixerBtn,
    SubBackBtn,
    SubActionBtn,
    SubRow(usize),
    SubOutputChip(usize),
    FocusModeTab(usize),
    FocusStart,
    FocusReset,
    FocusMinus,
    FocusPlus,
    CalPrev,
    CalNext,
    CalAddEvent,
    CalDay(usize),
    NoteRow(usize),
    NoteDelete(usize),
    NoteAddClip,
    NoteClearDone,
    ClipRow(usize),
    ClipClear,
    ShelfRow(usize),
    ShelfRemove(usize),
    ShelfClear,
}

/// State snapshot for the cached **expanded 8-tab Dynamic Island** UI texture.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpandedUiModel {
    pub target_panel: RectF,
    pub active_tab: NotchTab,
    pub controls_sub: ControlsSubView,
    pub shape: NotchShape,
    pub pinned: bool,
    pub clock: ClockSnapshot,
    pub media: MediaSnapshot,
    pub controls: ControlsSnapshot,
    pub wifi_networks: Vec<WifiNetwork>,
    pub bt_devices: Vec<BluetoothDevice>,
    pub audio_outputs: Vec<AudioOutputDevice>,
    pub app_sessions: Vec<AppAudioSession>,
    pub system: SystemSnapshot,
    pub focus: FocusSnapshot,
    pub calendar: CalendarState,
    pub calendar_events: Vec<CalendarEvent>,
    pub notes: Vec<QuickNote>,
    pub clipboard: ClipboardSnapshot,
    pub shelf: ShelfSnapshot,
    pub locale: Locale,
    pub ink: InkPalette,
    pub accent: Rgba8,
    pub enabled_tabs: [bool; 8],
    pub hover: HoverItem,
    pub eq_phase: u32,
}

/// Reusable `cosmic-text` font engine + cached Lucide SVG + HiDPI rasterizer.
pub struct Overlay2d {
    font_system: FontSystem,
    swash_cache: SwashCache,
    lucide: LucideCache,
    accent: Rgba8,
    width: u32,
    height: u32,
    scale: f32,
    pixels: Vec<u8>,
}

// Restrained semantic tones (primary accent comes dynamically from `self.accent` / `config.accent_rgb`).
const APPLE_BLUE: Rgba8 = DEFAULT_ACCENT;
const APPLE_GREEN: Rgba8 = Rgba8::new(48, 209, 88, 240);
const APPLE_ORANGE: Rgba8 = Rgba8::new(255, 159, 10, 240);
const APPLE_RED: Rgba8 = Rgba8::new(255, 69, 58, 240);
const APPLE_TEAL: Rgba8 = Rgba8::new(100, 210, 255, 240);
const APPLE_PURPLE: Rgba8 = Rgba8::new(191, 90, 242, 240);

impl Overlay2d {
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            lucide: LucideCache::new(),
            accent: DEFAULT_ACCENT,
            width,
            height,
            scale,
            pixels: vec![0u8; (width * height * 4) as usize],
        }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Rasterizes the compact collapsed pill into `self.pixels`.
    pub fn render_collapsed(&mut self, model: &CollapsedUiModel) {
        self.pixels.fill(0);
        self.accent = model.accent;
        let pill = model.target_pill;

        match model.mode {
            CollapsedMode::Toast => {
                if let Some(toast) = &model.toast {
                    self.draw_collapsed_toast(pill, toast, model.ink);
                } else {
                    self.draw_collapsed_clock(
                        pill,
                        &model.clock,
                        model.ink,
                        model.show_time,
                        model.show_date,
                    );
                }
            }
            CollapsedMode::Media if model.media.active => {
                self.draw_collapsed_media(pill, &model.media, model.ink, model.eq_phase);
            }
            CollapsedMode::Focus if model.focus.running => {
                self.draw_collapsed_focus(pill, &model.focus, model.ink);
            }
            _ => {
                self.draw_collapsed_clock(
                    pill,
                    &model.clock,
                    model.ink,
                    model.show_time,
                    model.show_date,
                );
            }
        }

        if let Some((bubble_rect, kind)) = &model.side_bubble {
            self.draw_side_bubble(*bubble_rect, kind, model.ink);
        }
    }

    /// Rasterizes the 8-tab WinOrbit-inspired Apple Liquid Glass expanded panel into `self.pixels`.
    pub fn render_expanded(&mut self, model: &ExpandedUiModel, metrics: &NotchMetrics) {
        self.pixels.fill(0);
        self.accent = model.accent;
        let panel = model.target_panel;

        self.draw_top_bar(panel, metrics, model);

        match model.active_tab {
            NotchTab::Media => self.draw_tab_media(panel, metrics, model),
            NotchTab::System => self.draw_tab_system(panel, metrics, model),
            NotchTab::Controls => match model.controls_sub {
                ControlsSubView::Main => self.draw_tab_controls(panel, metrics, model),
                ControlsSubView::Wifi => self.draw_controls_wifi_sheet(panel, metrics, model),
                ControlsSubView::Bluetooth => self.draw_controls_bt_sheet(panel, metrics, model),
                ControlsSubView::AudioMixer => {
                    self.draw_controls_mixer_sheet(panel, metrics, model)
                }
            },
            NotchTab::Focus => self.draw_tab_focus(panel, metrics, model),
            NotchTab::Calendar => self.draw_tab_calendar(panel, metrics, model),
            NotchTab::Notes => self.draw_tab_notes(panel, metrics, model),
            NotchTab::Clipboard => self.draw_tab_clipboard(panel, metrics, model),
            NotchTab::Shelf => self.draw_tab_shelf(panel, metrics, model),
        }

        // Subtle hover tooltip pill below hovered top-bar icon so icons are effortlessly discoverable.
        let tb = metrics.tab_bar(panel);
        let s = clock::strings(model.locale);
        let tip_target: Option<(RectF, &str)> = match model.hover {
            HoverItem::Tab(idx) => NotchTab::ALL
                .get(idx)
                .map(|tab| (tb.tabs[idx], clock::tab_label(model.locale, *tab))),
            HoverItem::SettingsBtn => Some((tb.settings_btn, s.settings)),
            HoverItem::PinBtn => Some((tb.pin_btn, "Pin")),
            HoverItem::GlassBtn => Some((tb.glass_btn, s.glass_look)),
            HoverItem::CollapseBtn => Some((tb.collapse_btn, "Hide")),
            _ => None,
        };
        if let Some((r, lbl)) = tip_target {
            let tw = self.measure_text(lbl, 10.0, Weight::SEMIBOLD);
            let box_w = tw + 14.0;
            let bx =
                (r.center_x() - box_w * 0.5).clamp(panel.x + 10.0, panel.right() - 10.0 - box_w);
            let tip = RectF::new(bx, tb.track.bottom() + 3.0, box_w, 18.0);
            self.fill_rounded_rect(
                tip,
                6.0,
                Rgba8::new(18, 20, 28, 228),
                Rgba8::new(255, 255, 255, 42),
            );
            self.draw_text(
                lbl,
                tip.center_x() - tw * 0.5,
                tip.center_y() - 6.8,
                10.0,
                13.5,
                Weight::SEMIBOLD,
                Rgba8::new(255, 255, 255, 245),
            );
        }
    }

    fn draw_side_bubble(&mut self, rect: RectF, kind: &SideBubbleKind, ink: InkPalette) {
        let cy = rect.center_y();
        let (icon, col, label): (LucideIcon, Rgba8, String) = match kind {
            SideBubbleKind::CapsLock(on) => (
                LucideIcon::Lock,
                if *on { self.accent } else { ink.secondary },
                if *on { "Caps On" } else { "Caps Off" }.to_string(),
            ),
            SideBubbleKind::NumLock(on) => (
                LucideIcon::Lock,
                if *on { self.accent } else { ink.secondary },
                if *on { "Num On" } else { "Num Off" }.to_string(),
            ),
            SideBubbleKind::PrivacyMic(app) => (LucideIcon::Mic, APPLE_ORANGE, app.clone()),
            SideBubbleKind::PrivacyCam(app) => (LucideIcon::Video, APPLE_GREEN, app.clone()),
            SideBubbleKind::Copied => (LucideIcon::Check, APPLE_GREEN, "Copied".to_string()),
            SideBubbleKind::Download(name) => (LucideIcon::Download, self.accent, name.clone()),
            SideBubbleKind::Bluetooth {
                name,
                connected,
                battery,
            } => {
                let txt = match battery {
                    Some(b) => format!("{name} · {b}%"),
                    None => name.clone(),
                };
                (
                    LucideIcon::Bluetooth,
                    if *connected {
                        self.accent
                    } else {
                        ink.secondary
                    },
                    txt,
                )
            }
            SideBubbleKind::Reminder(txt) => (LucideIcon::Bell, APPLE_ORANGE, txt.clone()),
            SideBubbleKind::Info(txt) => (LucideIcon::Sparkles, self.accent, txt.clone()),
        };

        self.draw_lucide(icon, rect.x + 15.0, cy, 13.0, col);
        let max_w = (rect.width - 34.0).max(24.0);
        let clipped = self.truncate_text(&label, max_w, 11.0, Weight::SEMIBOLD);
        self.draw_text(
            &clipped,
            rect.x + 26.0,
            cy - 7.5,
            11.0,
            15.0,
            Weight::SEMIBOLD,
            ink.primary,
        );
    }

    // ------------------------------------------------------------------------
    // Collapsed Pill Views
    // ------------------------------------------------------------------------

    fn draw_collapsed_clock(
        &mut self,
        pill: RectF,
        clk: &ClockSnapshot,
        ink: InkPalette,
        show_time: bool,
        show_date: bool,
    ) {
        let cy = pill.center_y();
        match (show_time, show_date) {
            (false, false) => {}
            (true, false) => {
                let time_w = self.measure_text(&clk.time_hm, 12.5, Weight::SEMIBOLD);
                self.draw_text(
                    &clk.time_hm,
                    pill.center_x() - time_w * 0.5,
                    cy - 8.5,
                    12.5,
                    17.0,
                    Weight::SEMIBOLD,
                    ink.primary,
                );
            }
            (false, true) => {
                let date_w = self.measure_text(&clk.short_date, 11.5, Weight::SEMIBOLD);
                self.draw_text(
                    &clk.short_date,
                    pill.center_x() - date_w * 0.5,
                    cy - 7.8,
                    11.5,
                    16.0,
                    Weight::SEMIBOLD,
                    ink.primary,
                );
            }
            (true, true) => {
                let time_str = &clk.time_hm;
                let sep = "·";
                let date_str = &clk.short_date;

                let time_w = self.measure_text(time_str, 12.5, Weight::SEMIBOLD);
                let sep_w = self.measure_text(sep, 12.5, Weight::NORMAL);
                let date_w = self.measure_text(date_str, 11.5, Weight::NORMAL);

                let gap = 7.0;
                let total = time_w + gap + sep_w + gap + date_w;
                let x0 = pill.center_x() - total * 0.5;

                self.draw_text(
                    time_str,
                    x0,
                    cy - 8.5,
                    12.5,
                    17.0,
                    Weight::SEMIBOLD,
                    ink.primary,
                );
                self.draw_text(
                    sep,
                    x0 + time_w + gap,
                    cy - 8.5,
                    12.5,
                    17.0,
                    Weight::NORMAL,
                    ink.muted,
                );
                self.draw_text(
                    date_str,
                    x0 + time_w + gap + sep_w + gap,
                    cy - 7.8,
                    11.5,
                    16.0,
                    Weight::NORMAL,
                    ink.secondary,
                );
            }
        }
    }

    fn draw_collapsed_media(
        &mut self,
        pill: RectF,
        media: &MediaSnapshot,
        ink: InkPalette,
        eq_phase: u32,
    ) {
        let pad_x = 8.0;
        let art_size = 20.0;
        let art_rect = RectF::new(
            pill.x + pad_x,
            pill.center_y() - art_size * 0.5,
            art_size,
            art_size,
        );
        self.draw_artwork_or_note(art_rect, 7.0, media.artwork.as_ref(), ink);

        let eq_w = 22.0;
        let eq_x = pill.right() - pad_x - eq_w;
        let accent = media
            .accent_rgb
            .map(|[r, g, b]| Rgba8::new(r, g, b, 240))
            .unwrap_or(self.accent);
        self.draw_equalizer(
            eq_x,
            pill.center_y(),
            14.0,
            media.playing,
            media.audio_level,
            eq_phase,
            accent,
            ink.muted,
        );

        let text_x = art_rect.right() + 8.0;
        let max_text_w = (eq_x - 8.0 - text_x).max(40.0);
        let raw_title = if media.title.is_empty() {
            &media.app_name
        } else {
            &media.title
        };
        let clipped = self.truncate_text(raw_title, max_text_w, 12.0, Weight::SEMIBOLD);
        self.draw_text(
            &clipped,
            text_x,
            pill.center_y() - 8.2,
            12.0,
            16.5,
            Weight::SEMIBOLD,
            ink.primary,
        );
    }

    fn draw_collapsed_focus(&mut self, pill: RectF, focus: &FocusSnapshot, ink: InkPalette) {
        let dot_x = pill.x + 15.0;
        self.fill_circle(dot_x, pill.center_y(), 4.0, self.accent);

        let rem = focus.formatted_display();
        let rem_w = self.measure_text(&rem, 12.5, Weight::SEMIBOLD);
        self.draw_text(
            match focus.mode {
                FocusMode::Focus => "Focus",
                FocusMode::Countdown => "Timer",
                FocusMode::Stopwatch => "Watch",
            },
            dot_x + 10.0,
            pill.center_y() - 8.0,
            11.5,
            16.0,
            Weight::NORMAL,
            ink.secondary,
        );
        self.draw_text(
            &rem,
            pill.right() - 14.0 - rem_w,
            pill.center_y() - 8.5,
            12.5,
            17.0,
            Weight::SEMIBOLD,
            ink.primary,
        );
    }

    fn draw_collapsed_toast(&mut self, pill: RectF, toast: &ToastKind, ink: InkPalette) {
        let cy = pill.center_y();
        match toast {
            ToastKind::Volume { percent, muted } => {
                let icon_color = if *muted { APPLE_RED } else { ink.primary };
                self.draw_icon_speaker(pill.x + 18.0, cy, 12.0, *muted, icon_color);
                let bar = RectF::new(pill.x + 34.0, cy - 3.0, pill.width - 80.0, 6.0);
                let frac = if *muted { 0.0 } else { *percent as f32 / 100.0 };
                self.draw_progress_bar(bar, frac, ink.button_fill, self.accent);
                let label = if *muted {
                    "0%".to_string()
                } else {
                    format!("{percent}%")
                };
                let lw = self.measure_text(&label, 11.5, Weight::SEMIBOLD);
                self.draw_text(
                    &label,
                    pill.right() - 12.0 - lw,
                    cy - 8.0,
                    11.5,
                    16.0,
                    Weight::SEMIBOLD,
                    ink.primary,
                );
            }
            ToastKind::Brightness { percent } => {
                self.draw_icon_sun(pill.x + 18.0, cy, 12.0, self.accent);
                let bar = RectF::new(pill.x + 34.0, cy - 3.0, pill.width - 80.0, 6.0);
                self.draw_progress_bar(bar, *percent as f32 / 100.0, ink.button_fill, self.accent);
                let label = format!("{percent}%");
                let lw = self.measure_text(&label, 11.5, Weight::SEMIBOLD);
                self.draw_text(
                    &label,
                    pill.right() - 12.0 - lw,
                    cy - 8.0,
                    11.5,
                    16.0,
                    Weight::SEMIBOLD,
                    ink.primary,
                );
            }
            ToastKind::Battery { percent, charging } => {
                let col = if *charging {
                    APPLE_GREEN
                } else if *percent <= 20 {
                    APPLE_RED
                } else {
                    ink.primary
                };
                let bat_icon = if *charging {
                    LucideIcon::BatteryCharging
                } else {
                    LucideIcon::Battery
                };
                self.draw_lucide(bat_icon, pill.x + 18.0, cy, 14.0, col);
                let bar = RectF::new(pill.x + 34.0, cy - 3.0, pill.width - 80.0, 6.0);
                self.draw_progress_bar(bar, *percent as f32 / 100.0, ink.button_fill, col);
                let label = format!("{percent}%");
                let lw = self.measure_text(&label, 11.5, Weight::SEMIBOLD);
                self.draw_text(
                    &label,
                    pill.right() - 12.0 - lw,
                    cy - 8.0,
                    11.5,
                    16.0,
                    Weight::SEMIBOLD,
                    col,
                );
            }
            ToastKind::Info { label } => {
                let tw = self.measure_text(label, 12.0, Weight::SEMIBOLD);
                self.draw_text(
                    label,
                    pill.center_x() - tw * 0.5,
                    cy - 8.0,
                    12.0,
                    16.0,
                    Weight::SEMIBOLD,
                    ink.primary,
                );
            }
        }
    }

    // ------------------------------------------------------------------------
    // Top Icon Navigation Rail + Right Action Icons (WinOrbit-Parity, Apple Polish)
    // ------------------------------------------------------------------------

    fn draw_top_bar(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let tb = metrics.tab_bar(panel);
        let dark = model.ink.dark_backdrop;
        let track_fill = if dark {
            Rgba8::new(255, 255, 255, 18)
        } else {
            Rgba8::new(0, 0, 0, 16)
        };
        let active_fill = if dark {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 84)
        } else {
            Rgba8::new(255, 255, 255, 200)
        };
        let active_border = if dark {
            Rgba8::new(255, 255, 255, 52)
        } else {
            Rgba8::new(0, 0, 0, 28)
        };
        let hover_fill = if dark {
            Rgba8::new(255, 255, 255, 24)
        } else {
            Rgba8::new(0, 0, 0, 18)
        };

        self.fill_rounded_rect(tb.track, 11.0, track_fill, Rgba8::new(0, 0, 0, 0));

        for (i, tab) in NotchTab::ALL.iter().enumerate() {
            let r = tb.tabs[i];
            let enabled = model.enabled_tabs[i];
            let active = *tab == model.active_tab;
            let hover = enabled && model.hover == HoverItem::Tab(i);

            if active {
                self.fill_rounded_rect(r, 8.0, active_fill, active_border);
            } else if hover {
                self.fill_rounded_rect(r, 8.0, hover_fill, Rgba8::new(0, 0, 0, 0));
            }

            let col = if active || hover {
                model.ink.primary
            } else if enabled {
                model.ink.secondary
            } else {
                scale_alpha(model.ink.muted, 0.35)
            };
            self.draw_tab_icon(*tab, r.center_x(), r.center_y(), col);
        }

        // Right-aligned Action Icons: Settings, Pin, Glass Preset, Collapse (^)
        let draw_action_bg = |this: &mut Self, rect: RectF, active: bool, hover: bool| {
            if active {
                this.fill_rounded_rect(rect, 9.0, active_fill, active_border);
            } else if hover {
                this.fill_rounded_rect(rect, 9.0, hover_fill, Rgba8::new(0, 0, 0, 0));
            }
        };

        draw_action_bg(
            self,
            tb.settings_btn,
            false,
            model.hover == HoverItem::SettingsBtn,
        );
        self.draw_lucide(
            LucideIcon::Settings,
            tb.settings_btn.center_x(),
            tb.settings_btn.center_y(),
            13.5,
            if model.hover == HoverItem::SettingsBtn {
                model.ink.primary
            } else {
                model.ink.secondary
            },
        );

        draw_action_bg(
            self,
            tb.pin_btn,
            model.pinned,
            model.hover == HoverItem::PinBtn,
        );
        self.draw_icon_pin(
            tb.pin_btn.center_x(),
            tb.pin_btn.center_y(),
            if model.pinned {
                self.accent
            } else {
                model.ink.secondary
            },
        );

        let clear_on = model.controls.preset == GlassPreset::Clear;
        draw_action_bg(
            self,
            tb.glass_btn,
            clear_on,
            model.hover == HoverItem::GlassBtn,
        );
        self.draw_icon_glass(
            tb.glass_btn.center_x(),
            tb.glass_btn.center_y(),
            if clear_on {
                self.accent
            } else {
                model.ink.secondary
            },
        );

        draw_action_bg(
            self,
            tb.collapse_btn,
            false,
            model.hover == HoverItem::CollapseBtn,
        );
        self.draw_icon_chevron_up(
            tb.collapse_btn.center_x(),
            tb.collapse_btn.center_y(),
            model.ink.secondary,
        );
    }

    // ------------------------------------------------------------------------
    // Tab 1: Media (WinOrbit Ergonomics + Apple Liquid Glass)
    // ------------------------------------------------------------------------

    fn draw_tab_media(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let ml = metrics.media_layout(panel);
        let c = metrics.content_area(panel);
        let s = clock::strings(model.locale);
        let media = &model.media;
        let ink = model.ink;

        let accent = media
            .accent_rgb
            .map(|[r, g, b]| Rgba8::new(r, g, b, 240))
            .unwrap_or(self.accent);

        // Large 78×78 concentric rounded album art
        self.draw_artwork_or_note(ml.artwork, 13.0, media.artwork.as_ref(), ink);

        let tx = ml.artwork.right() + 14.0;
        let eq_w = 26.0;
        let max_w = (c.right() - eq_w - 8.0 - tx).max(120.0);

        if media.active {
            let source = if media.app_name.is_empty() {
                "MUSIC".to_string()
            } else {
                media.app_name.to_uppercase()
            };
            let source_clip = self.truncate_text(&source, max_w, 10.0, Weight::SEMIBOLD);
            self.draw_text(
                &source_clip,
                tx,
                ml.artwork.y + 6.0,
                10.0,
                13.0,
                Weight::SEMIBOLD,
                ink.muted,
            );

            let title = self.truncate_text(
                if media.title.is_empty() {
                    &media.app_name
                } else {
                    &media.title
                },
                max_w,
                16.0,
                Weight::SEMIBOLD,
            );
            self.draw_text(
                &title,
                tx,
                ml.artwork.y + 24.0,
                16.0,
                21.0,
                Weight::SEMIBOLD,
                ink.primary,
            );

            let sub_raw = match (media.artist.is_empty(), media.album.is_empty()) {
                (false, false) => format!("{} · {}", media.artist, media.album),
                (false, true) => media.artist.clone(),
                (true, false) => media.album.clone(),
                (true, true) => media.app_name.clone(),
            };
            let sub = self.truncate_text(&sub_raw, max_w, 12.0, Weight::NORMAL);
            self.draw_text(
                &sub,
                tx,
                ml.artwork.y + 49.0,
                12.0,
                16.5,
                Weight::NORMAL,
                ink.secondary,
            );

            self.draw_equalizer(
                c.right() - eq_w,
                ml.artwork.center_y(),
                22.0,
                media.playing,
                media.audio_level,
                model.eq_phase,
                accent,
                ink.muted,
            );
        } else {
            self.draw_text(
                s.nothing_playing,
                tx,
                ml.artwork.y + 18.0,
                15.5,
                20.0,
                Weight::SEMIBOLD,
                ink.primary,
            );
            let hint = self.truncate_text(s.media_hint, c.right() - tx, 11.5, Weight::NORMAL);
            self.draw_text(
                &hint,
                tx,
                ml.artwork.y + 43.0,
                11.5,
                16.0,
                Weight::NORMAL,
                ink.muted,
            );
        }

        // Scrubber row: honest live timeline when the player publishes GSMTC duration, or calm
        // live indicator when a player (e.g. Orpheus) omits timeline metadata from Windows GSMTC.
        let cy_s = ml.scrubber.center_y();
        if media.active && !media.has_timeline {
            let track = RectF::new(c.x, cy_s - 2.0, c.width, 4.0);
            let track_bg = if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 28)
            } else {
                Rgba8::new(0, 0, 0, 22)
            };
            self.draw_progress_bar(
                track,
                if media.playing { 1.0 } else { 0.0 },
                track_bg,
                Rgba8::new(accent.r, accent.g, accent.b, 130),
            );
            let live_note = if media.playing {
                format!(
                    "Live playback · {}",
                    if media.app_name.is_empty() {
                        "Audio"
                    } else {
                        &media.app_name
                    }
                )
            } else {
                "Paused".to_string()
            };
            let lw = self.measure_text(&live_note, 10.0, Weight::NORMAL);
            self.draw_text(
                &live_note,
                c.center_x() - lw * 0.5,
                cy_s - 18.0,
                10.0,
                13.5,
                Weight::NORMAL,
                ink.muted,
            );
        } else {
            let pos_str = format_mmss(media.position_secs.max(0.0) as u64);
            let dur_str = if media.duration_secs > 0.5 {
                format_mmss(media.duration_secs as u64)
            } else {
                "--:--".to_string()
            };
            self.draw_text(
                &pos_str,
                c.x,
                cy_s - 7.5,
                10.5,
                14.0,
                Weight::NORMAL,
                ink.secondary,
            );
            let dw = self.measure_text(&dur_str, 10.5, Weight::NORMAL);
            self.draw_text(
                &dur_str,
                c.right() - dw,
                cy_s - 7.5,
                10.5,
                14.0,
                Weight::NORMAL,
                ink.secondary,
            );
            self.draw_thumb_slider(
                ml.scrubber,
                if media.active { media.progress() } else { 0.0 },
                accent,
                ink,
            );
        }

        // Transport row: [-10] [|<] (Play/Pause) [>|] [+10]   [VolIcon][===Slider===]
        let hover_bg = if ink.dark_backdrop {
            Rgba8::new(255, 255, 255, 26)
        } else {
            Rgba8::new(0, 0, 0, 18)
        };

        if model.hover == HoverItem::MediaBack10 {
            self.fill_rounded_rect(ml.back_10_btn, 9.0, hover_bg, Rgba8::new(0, 0, 0, 0));
        }
        let b10_w = self.measure_text("-10", 11.5, Weight::SEMIBOLD);
        self.draw_text(
            "-10",
            ml.back_10_btn.center_x() - b10_w * 0.5,
            ml.back_10_btn.center_y() - 7.8,
            11.5,
            15.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        if model.hover == HoverItem::MediaPrev {
            self.fill_circle(
                ml.prev_btn.center_x(),
                ml.prev_btn.center_y(),
                15.0,
                hover_bg,
            );
        }
        self.draw_icon_prev(
            ml.prev_btn.center_x(),
            ml.prev_btn.center_y(),
            13.0,
            ink.primary,
        );

        let play_bg = if model.hover == HoverItem::MediaPlay {
            Rgba8::new(
                accent.r.saturating_add(16),
                accent.g.saturating_add(16),
                accent.b.saturating_add(16),
                250,
            )
        } else {
            accent
        };
        let play_glyph = Rgba8::new(255, 255, 255, 250);
        self.fill_circle(
            ml.play_btn.center_x(),
            ml.play_btn.center_y(),
            ml.play_btn.width * 0.5,
            play_bg,
        );
        if media.playing {
            self.draw_icon_pause(
                ml.play_btn.center_x(),
                ml.play_btn.center_y(),
                15.0,
                play_glyph,
            );
        } else {
            self.draw_icon_play(
                ml.play_btn.center_x() + 1.0,
                ml.play_btn.center_y(),
                15.0,
                play_glyph,
            );
        }

        if model.hover == HoverItem::MediaNext {
            self.fill_circle(
                ml.next_btn.center_x(),
                ml.next_btn.center_y(),
                15.0,
                hover_bg,
            );
        }
        self.draw_icon_next(
            ml.next_btn.center_x(),
            ml.next_btn.center_y(),
            13.0,
            ink.primary,
        );

        if model.hover == HoverItem::MediaFwd10 {
            self.fill_rounded_rect(ml.fwd_10_btn, 9.0, hover_bg, Rgba8::new(0, 0, 0, 0));
        }
        let f10_w = self.measure_text("+10", 11.5, Weight::SEMIBOLD);
        self.draw_text(
            "+10",
            ml.fwd_10_btn.center_x() - f10_w * 0.5,
            ml.fwd_10_btn.center_y() - 7.8,
            11.5,
            15.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        // Inline Volume icon + mini slider on bottom right
        let vol_col = if model.controls.muted {
            APPLE_RED
        } else {
            ink.secondary
        };
        self.draw_icon_speaker(
            ml.vol_mute_btn.center_x(),
            ml.vol_mute_btn.center_y(),
            13.0,
            model.controls.muted,
            vol_col,
        );
        let vol_frac = if model.controls.muted {
            0.0
        } else {
            model.controls.volume
        };
        self.draw_thumb_slider(ml.vol_slider, vol_frac, accent, ink);
    }

    // ------------------------------------------------------------------------
    // Tab 2: System (WinOrbit 6-Card Telemetry Grid with Live Sparklines)
    // ------------------------------------------------------------------------

    fn draw_tab_system(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let sl = metrics.system_layout(panel);
        let s = clock::strings(model.locale);
        let sys = &model.system;
        let ink = model.ink;

        let card_fill = if ink.dark_backdrop {
            Rgba8::new(255, 255, 255, 16)
        } else {
            Rgba8::new(0, 0, 0, 14)
        };
        let card_border = if ink.dark_backdrop {
            Rgba8::new(255, 255, 255, 28)
        } else {
            Rgba8::new(0, 0, 0, 22)
        };

        // Card 0: CPU + sparkline
        self.draw_sparkline_card(
            sl.cards[0],
            LucideIcon::Cpu,
            s.cpu,
            &format!("{}%", sys.cpu_percent.round() as u32),
            "",
            &sys.cpu_history,
            APPLE_TEAL,
            card_fill,
            card_border,
            ink,
        );

        // Card 1: Memory + sparkline
        self.draw_sparkline_card(
            sl.cards[1],
            LucideIcon::MemoryStick,
            s.memory,
            &format!("{}%", sys.ram_percent.round() as u32),
            &format!("{:.1}/{:.0} GB", sys.ram_used_gb, sys.ram_total_gb),
            &sys.ram_history,
            APPLE_ORANGE,
            card_fill,
            card_border,
            ink,
        );

        // Card 2: Battery + bar
        let (bat_val, bat_sub, bat_frac, bat_col) = if sys.battery.present {
            let col = if sys.battery.charging {
                APPLE_GREEN
            } else if sys.battery.percent <= 20 {
                APPLE_RED
            } else {
                APPLE_GREEN
            };
            let sub = if sys.battery.charging {
                s.charging
            } else {
                s.on_battery
            };
            (
                format!("{}%", sys.battery.percent),
                sub.to_string(),
                sys.battery.percent as f32 / 100.0,
                col,
            )
        } else {
            (
                "AC".to_string(),
                s.desktop_power.to_string(),
                1.0,
                APPLE_GREEN,
            )
        };
        let bat_icon = if sys.battery.charging {
            LucideIcon::BatteryCharging
        } else {
            LucideIcon::Battery
        };
        self.draw_bar_card(
            sl.cards[2],
            bat_icon,
            s.battery,
            &bat_val,
            &bat_sub,
            bat_frac,
            bat_col,
            card_fill,
            card_border,
            ink,
        );

        // Card 3: Network + sparkline
        let net_rx = format_rate(sys.net_rx_kbps);
        let net_tx = format!("↑ {}", format_rate(sys.net_tx_kbps));
        self.draw_sparkline_card(
            sl.cards[3],
            LucideIcon::ArrowUpDown,
            s.network,
            &net_rx,
            &net_tx,
            &sys.net_history,
            APPLE_BLUE,
            card_fill,
            card_border,
            ink,
        );

        // Card 4: Disk + usage bar
        self.draw_bar_card(
            sl.cards[4],
            LucideIcon::HardDrive,
            s.disk,
            &format!("{}%", sys.disk_percent.round() as u32),
            &format!("{:.0} GB {}", sys.disk_free_gb, s.storage_free),
            (sys.disk_percent / 100.0).clamp(0.0, 1.0),
            APPLE_PURPLE,
            card_fill,
            card_border,
            ink,
        );

        // Card 5: Uptime + power status bar
        let power_sub = if sys.battery.present && !sys.battery.ac_online {
            s.on_battery
        } else {
            s.desktop_power
        };
        self.draw_bar_card(
            sl.cards[5],
            LucideIcon::Clock,
            s.uptime,
            &format_uptime(sys.uptime_secs),
            power_sub,
            1.0,
            APPLE_BLUE,
            card_fill,
            card_border,
            ink,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sparkline_card(
        &mut self,
        card: RectF,
        icon: LucideIcon,
        title: &str,
        hero: &str,
        subtitle: &str,
        history: &[u8],
        accent: Rgba8,
        fill: Rgba8,
        border: Rgba8,
        ink: InkPalette,
    ) {
        self.fill_rounded_rect(card, 12.0, fill, border);
        self.draw_lucide(icon, card.x + 16.0, card.y + 15.0, 12.5, accent);
        self.draw_text(
            title,
            card.x + 26.0,
            card.y + 8.5,
            9.5,
            13.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );
        self.draw_text(
            hero,
            card.x + 11.0,
            card.y + 26.0,
            18.5,
            23.0,
            Weight::SEMIBOLD,
            ink.primary,
        );
        if !subtitle.is_empty() {
            let sw = self.measure_text(subtitle, 10.0, Weight::NORMAL);
            self.draw_text(
                subtitle,
                (card.right() - 10.0 - sw).max(card.x + 10.0),
                card.y + 52.0,
                10.0,
                13.5,
                Weight::NORMAL,
                ink.secondary,
            );
        }

        // Crisp anti-aliased bottom sparkline
        let spark_rect = RectF::new(card.x + 10.0, card.bottom() - 24.0, card.width - 20.0, 16.0);
        self.draw_sparkline(spark_rect, history, accent);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bar_card(
        &mut self,
        card: RectF,
        icon: LucideIcon,
        title: &str,
        hero: &str,
        subtitle: &str,
        frac: f32,
        accent: Rgba8,
        fill: Rgba8,
        border: Rgba8,
        ink: InkPalette,
    ) {
        self.fill_rounded_rect(card, 12.0, fill, border);
        self.draw_lucide(icon, card.x + 16.0, card.y + 15.0, 12.5, accent);
        self.draw_text(
            title,
            card.x + 26.0,
            card.y + 8.5,
            9.5,
            13.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );
        self.draw_text(
            hero,
            card.x + 11.0,
            card.y + 26.0,
            18.5,
            23.0,
            Weight::SEMIBOLD,
            ink.primary,
        );
        self.draw_text(
            subtitle,
            card.x + 11.0,
            card.y + 53.0,
            10.5,
            14.0,
            Weight::NORMAL,
            ink.secondary,
        );
        let bar = RectF::new(card.x + 10.0, card.bottom() - 14.0, card.width - 20.0, 4.5);
        self.draw_progress_bar(bar, frac, ink.button_fill, accent);
    }

    // ------------------------------------------------------------------------
    // Tab 3: Controls (WinOrbit 2 Sliders + 4×2 8-Tile Control Center)
    // ------------------------------------------------------------------------

    fn draw_tab_controls(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let cl = metrics.controls_layout(panel);
        let c = metrics.content_area(panel);
        let s = clock::strings(model.locale);
        let ctl = &model.controls;
        let ink = model.ink;

        // Row 1: Volume icon + slider with thumb + %
        let vol_col = if ctl.muted { APPLE_RED } else { ink.primary };
        self.draw_icon_speaker(
            cl.volume_mute_btn.center_x(),
            cl.volume_mute_btn.center_y(),
            13.5,
            ctl.muted,
            vol_col,
        );
        let vol_frac = if ctl.muted { 0.0 } else { ctl.volume };
        self.draw_thumb_slider(cl.volume_slider, vol_frac, self.accent, ink);
        let vol_txt = if ctl.muted {
            "0%".to_string()
        } else {
            format!("{}%", (ctl.volume * 100.0).round() as u32)
        };
        let vw = self.measure_text(&vol_txt, 11.5, Weight::SEMIBOLD);
        self.draw_text(
            &vol_txt,
            cl.mixer_btn.x - 6.0 - vw,
            cl.volume_slider.center_y() - 7.8,
            11.5,
            15.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );
        if model.hover == HoverItem::ControlMixerBtn {
            self.fill_rounded_rect(cl.mixer_btn, 7.0, ink.button_fill, ink.button_border);
        }
        self.draw_lucide(
            LucideIcon::Headphones,
            cl.mixer_btn.center_x(),
            cl.mixer_btn.center_y(),
            14.0,
            if model.hover == HoverItem::ControlMixerBtn {
                self.accent
            } else {
                ink.secondary
            },
        );

        // Row 2: Brightness sun icon + slider with thumb + %
        let br_val = ctl.brightness.unwrap_or(0.0);
        self.draw_icon_sun(
            cl.brightness_icon_rect.center_x(),
            cl.brightness_icon_rect.center_y(),
            13.5,
            if ctl.brightness.is_some() {
                ink.primary
            } else {
                ink.muted
            },
        );
        self.draw_thumb_slider(
            cl.brightness_slider,
            br_val,
            if ctl.brightness.is_some() {
                self.accent
            } else {
                ink.muted
            },
            ink,
        );
        let br_txt = match ctl.brightness {
            Some(v) => format!("{}%", (v * 100.0).round() as u32),
            None => s.unavailable.to_string(),
        };
        let bw = self.measure_text(&br_txt, 11.5, Weight::SEMIBOLD);
        self.draw_text(
            &br_txt,
            c.right() - bw,
            cl.brightness_slider.center_y() - 7.8,
            11.5,
            15.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        // 4×2 Tile Grid — unified Apple Blue accent across all active controls (customizable later in Settings)
        let focus_sub = if model.focus.running {
            model.focus.formatted_display()
        } else {
            format!("{} min", model.focus.total_secs / 60)
        };
        let connected_ssid = model
            .wifi_networks
            .iter()
            .find(|n| n.connected)
            .map(|n| n.ssid.as_str());
        let wifi_active = ctl.wifi_on == Some(true) || connected_ssid.is_some();
        let wifi_sub = if let Some(ssid) = connected_ssid {
            self.truncate_text(ssid, cl.tiles[0].width - 14.0, 9.5, Weight::NORMAL)
        } else {
            match ctl.wifi_on {
                Some(true) => s.on.to_string(),
                Some(false) => s.off.to_string(),
                None => s.unavailable.to_string(),
            }
        };
        let connected_bt = model
            .bt_devices
            .iter()
            .find(|d| d.connected)
            .map(|d| d.name.as_str());
        let bt_active = ctl.bluetooth_on == Some(true) || connected_bt.is_some();
        let bt_sub = if let Some(name) = connected_bt {
            self.truncate_text(name, cl.tiles[1].width - 14.0, 9.5, Weight::NORMAL)
        } else {
            match ctl.bluetooth_on {
                Some(true) => s.on.to_string(),
                Some(false) => s.off.to_string(),
                None if !model.bt_devices.is_empty() => {
                    format!("{} paired", model.bt_devices.len())
                }
                None => s.unavailable.to_string(),
            }
        };

        let tiles: [(u8, &str, String, bool, Rgba8); 8] = [
            (0, s.wifi, wifi_sub, wifi_active, self.accent),
            (1, s.bluetooth, bt_sub, bt_active, self.accent),
            (
                2,
                s.dark_mode,
                if ctl.dark_mode {
                    s.dark.to_string()
                } else {
                    s.light.to_string()
                },
                ctl.dark_mode,
                self.accent,
            ),
            (
                3,
                s.keep_awake,
                if ctl.keep_awake {
                    s.on.to_string()
                } else {
                    s.off.to_string()
                },
                ctl.keep_awake,
                self.accent,
            ),
            (
                4,
                s.mic,
                match ctl.mic_muted {
                    Some(true) => s.muted.to_string(),
                    Some(false) => s.on.to_string(),
                    None => s.unavailable.to_string(),
                },
                ctl.mic_muted == Some(true),
                self.accent,
            ),
            (
                5,
                s.focus_title,
                focus_sub,
                model.focus.running,
                self.accent,
            ),
            (
                6,
                s.live_glass,
                if ctl.live_glass {
                    s.live.to_string()
                } else {
                    s.wallpaper.to_string()
                },
                ctl.live_glass,
                self.accent,
            ),
            (
                7,
                s.glass_look,
                clock::preset_label(model.locale, ctl.preset).to_string(),
                ctl.preset == GlassPreset::Clear,
                self.accent,
            ),
        ];

        for (i, (icon_id, label, sub, active, accent)) in tiles.iter().enumerate() {
            let rect = cl.tiles[i];
            let hovered = model.hover == HoverItem::ControlTile(i);
            let fill = if *active {
                Rgba8::new(
                    accent.r,
                    accent.g,
                    accent.b,
                    if hovered { 195 } else { 158 },
                )
            } else if hovered {
                if ink.dark_backdrop {
                    Rgba8::new(255, 255, 255, 36)
                } else {
                    Rgba8::new(0, 0, 0, 26)
                }
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 18)
            } else {
                Rgba8::new(0, 0, 0, 14)
            };
            let border = if *active {
                Rgba8::new(255, 255, 255, 62)
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 28)
            } else {
                Rgba8::new(0, 0, 0, 22)
            };
            self.fill_rounded_rect(rect, 12.0, fill, border);

            let fg_primary = if *active {
                Rgba8::new(255, 255, 255, 250)
            } else {
                ink.primary
            };
            let fg_sub = if *active {
                Rgba8::new(240, 244, 255, 210)
            } else {
                ink.secondary
            };

            let tile_icon = match *icon_id {
                0 => LucideIcon::Wifi,
                1 => LucideIcon::Bluetooth,
                2 => LucideIcon::Moon,
                3 => LucideIcon::Coffee,
                4 => {
                    if *active {
                        LucideIcon::MicOff
                    } else {
                        LucideIcon::Mic
                    }
                }
                5 => LucideIcon::Timer,
                6 => LucideIcon::Eye,
                _ => LucideIcon::Sparkles,
            };
            self.draw_lucide(tile_icon, rect.center_x(), rect.y + 18.0, 16.0, fg_primary);
            let clipped = self.truncate_text(label, rect.width - 10.0, 11.0, Weight::SEMIBOLD);
            let lw = self.measure_text(&clipped, 11.0, Weight::SEMIBOLD);
            self.draw_text(
                &clipped,
                rect.center_x() - lw * 0.5,
                rect.y + 30.0,
                11.0,
                14.5,
                Weight::SEMIBOLD,
                fg_primary,
            );
            let sw = self.measure_text(sub, 9.5, Weight::NORMAL);
            self.draw_text(
                sub,
                rect.center_x() - sw * 0.5,
                rect.y + 45.0,
                9.5,
                13.0,
                Weight::NORMAL,
                fg_sub,
            );

            // Subtle Apple right-chevron indicator on Wi-Fi & Bluetooth tiles to open inline picker.
            if i == 0 || i == 1 {
                let picker_btn = if i == 0 {
                    cl.wifi_picker_btn
                } else {
                    cl.bt_picker_btn
                };
                let picker_hover = (i == 0 && model.hover == HoverItem::ControlWifiPicker)
                    || (i == 1 && model.hover == HoverItem::ControlBtPicker);
                if picker_hover {
                    self.fill_rounded_rect(
                        RectF::new(
                            picker_btn.x + 2.0,
                            picker_btn.y + 6.0,
                            picker_btn.width - 6.0,
                            picker_btn.height - 12.0,
                        ),
                        7.0,
                        Rgba8::new(255, 255, 255, 34),
                        Rgba8::new(0, 0, 0, 0),
                    );
                }
                self.draw_lucide(
                    LucideIcon::ChevronRight,
                    picker_btn.center_x() + 1.0,
                    picker_btn.y + 16.0,
                    12.0,
                    fg_sub,
                );
            }
        }
    }

    // ------------------------------------------------------------------------
    // Controls Inline Detail Sheets: Wi-Fi Picker, Bluetooth Picker, Audio Mixer
    // ------------------------------------------------------------------------

    fn draw_sub_header(
        &mut self,
        sub: notchly_core::SubListLayout,
        title: &str,
        action_label: &str,
        model: &ExpandedUiModel,
    ) {
        let ink = model.ink;
        let back_bg = if model.hover == HoverItem::SubBackBtn {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 80)
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(sub.back_btn, 8.0, back_bg, ink.button_border);
        self.draw_lucide(
            LucideIcon::ChevronLeft,
            sub.back_btn.x + 12.0,
            sub.back_btn.center_y(),
            13.0,
            ink.primary,
        );
        self.draw_text(
            "Back",
            sub.back_btn.x + 24.0,
            sub.back_btn.center_y() - 7.0,
            10.5,
            14.0,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let tw = self.measure_text(title, 12.5, Weight::SEMIBOLD);
        let center_x = (sub.back_btn.right() + sub.action_btn.x) * 0.5;
        self.draw_text(
            title,
            center_x - tw * 0.5,
            sub.back_btn.center_y() - 8.2,
            12.5,
            16.5,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let act_bg = if model.hover == HoverItem::SubActionBtn {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 80)
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(sub.action_btn, 8.0, act_bg, ink.button_border);
        let aw = self.measure_text(action_label, 10.5, Weight::SEMIBOLD);
        self.draw_text(
            action_label,
            sub.action_btn.center_x() - aw * 0.5,
            sub.action_btn.center_y() - 7.0,
            10.5,
            14.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );
    }

    fn draw_controls_wifi_sheet(
        &mut self,
        panel: RectF,
        metrics: &NotchMetrics,
        model: &ExpandedUiModel,
    ) {
        let sub = metrics.sub_list_layout(panel, false);
        let c = metrics.content_area(panel);
        let ink = model.ink;
        self.draw_sub_header(sub, "Wi-Fi Networks", "Win Settings", model);

        if model.wifi_networks.is_empty() {
            let msg = "No Wi-Fi networks found — click Win Settings or turn Wi-Fi On";
            let clipped = self.truncate_text(msg, c.width - 16.0, 11.5, Weight::NORMAL);
            let mw = self.measure_text(&clipped, 11.5, Weight::NORMAL);
            self.draw_text(
                &clipped,
                c.center_x() - mw * 0.5,
                c.center_y() + 6.0,
                11.5,
                15.5,
                Weight::NORMAL,
                ink.secondary,
            );
            return;
        }

        for (i, net) in model.wifi_networks.iter().take(5).enumerate() {
            let row = sub.rows[i];
            let hover = model.hover == HoverItem::SubRow(i);
            let fill = if net.connected {
                Rgba8::new(
                    self.accent.r,
                    self.accent.g,
                    self.accent.b,
                    if hover { 170 } else { 135 },
                )
            } else if hover {
                Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 64)
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 16)
            } else {
                Rgba8::new(0, 0, 0, 12)
            };
            let fg = if net.connected {
                Rgba8::new(255, 255, 255, 250)
            } else {
                ink.primary
            };
            self.fill_rounded_rect(row, 9.0, fill, ink.button_border);
            self.draw_lucide(LucideIcon::Wifi, row.x + 16.0, row.center_y(), 14.0, fg);

            let status = if net.connected {
                "Connected".to_string()
            } else if net.has_profile {
                format!("{}% · Saved", net.signal_percent)
            } else {
                format!("{}%", net.signal_percent)
            };
            let sw = self.measure_text(&status, 10.0, Weight::SEMIBOLD);
            let right_pad = if net.secured { 28.0 } else { 12.0 };
            let name_max = (row.width - 42.0 - sw - right_pad).max(80.0);
            let ssid = self.truncate_text(&net.ssid, name_max, 11.5, Weight::SEMIBOLD);
            self.draw_text(
                &ssid,
                row.x + 32.0,
                row.center_y() - 7.8,
                11.5,
                15.5,
                Weight::SEMIBOLD,
                fg,
            );
            self.draw_text(
                &status,
                row.right() - right_pad - sw,
                row.center_y() - 6.8,
                10.0,
                13.5,
                Weight::SEMIBOLD,
                if net.connected {
                    Rgba8::new(238, 245, 255, 225)
                } else {
                    ink.secondary
                },
            );
            if net.secured {
                self.draw_lucide(
                    LucideIcon::Lock,
                    row.right() - 14.0,
                    row.center_y(),
                    11.5,
                    if net.connected { fg } else { ink.muted },
                );
            }
        }
    }

    fn draw_controls_bt_sheet(
        &mut self,
        panel: RectF,
        metrics: &NotchMetrics,
        model: &ExpandedUiModel,
    ) {
        let sub = metrics.sub_list_layout(panel, false);
        let c = metrics.content_area(panel);
        let ink = model.ink;
        self.draw_sub_header(sub, "Bluetooth Devices", "Pair / Manage", model);

        if model.bt_devices.is_empty() {
            let msg = "No paired Bluetooth devices found — click Pair / Manage";
            let clipped = self.truncate_text(msg, c.width - 16.0, 11.5, Weight::NORMAL);
            let mw = self.measure_text(&clipped, 11.5, Weight::NORMAL);
            self.draw_text(
                &clipped,
                c.center_x() - mw * 0.5,
                c.center_y() + 6.0,
                11.5,
                15.5,
                Weight::NORMAL,
                ink.secondary,
            );
            return;
        }

        for (i, dev) in model.bt_devices.iter().take(5).enumerate() {
            let row = sub.rows[i];
            let hover = model.hover == HoverItem::SubRow(i);
            let fill = if dev.connected {
                Rgba8::new(
                    self.accent.r,
                    self.accent.g,
                    self.accent.b,
                    if hover { 170 } else { 135 },
                )
            } else if hover {
                Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 64)
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 16)
            } else {
                Rgba8::new(0, 0, 0, 12)
            };
            let fg = if dev.connected {
                Rgba8::new(255, 255, 255, 250)
            } else {
                ink.primary
            };
            self.fill_rounded_rect(row, 9.0, fill, ink.button_border);
            let icon = if dev.kind_label == "Audio" {
                LucideIcon::Headphones
            } else {
                LucideIcon::Bluetooth
            };
            self.draw_lucide(icon, row.x + 16.0, row.center_y(), 14.0, fg);

            let status = match (dev.connected, dev.battery_percent) {
                (true, Some(b)) => format!("Connected · {b}%"),
                (true, None) => format!("Connected · {}", dev.kind_label),
                (false, _) => format!("Paired · {}", dev.kind_label),
            };
            let sw = self.measure_text(&status, 10.0, Weight::SEMIBOLD);
            let name_max = (row.width - 48.0 - sw).max(80.0);
            let name = self.truncate_text(&dev.name, name_max, 11.5, Weight::SEMIBOLD);
            self.draw_text(
                &name,
                row.x + 32.0,
                row.center_y() - 7.8,
                11.5,
                15.5,
                Weight::SEMIBOLD,
                fg,
            );
            self.draw_text(
                &status,
                row.right() - 12.0 - sw,
                row.center_y() - 6.8,
                10.0,
                13.5,
                Weight::SEMIBOLD,
                if dev.connected {
                    Rgba8::new(238, 245, 255, 225)
                } else {
                    ink.secondary
                },
            );
        }
    }

    fn draw_controls_mixer_sheet(
        &mut self,
        panel: RectF,
        metrics: &NotchMetrics,
        model: &ExpandedUiModel,
    ) {
        let sub = metrics.sub_list_layout(panel, true);
        let c = metrics.content_area(panel);
        let ink = model.ink;
        self.draw_sub_header(sub, "Audio Output & Mixer", "Sound Settings", model);

        // Top output device switcher chips (up to 3 devices)
        for (i, dev) in model.audio_outputs.iter().take(3).enumerate() {
            let chip = sub.output_chips[i];
            let hover = model.hover == HoverItem::SubOutputChip(i);
            let fill = if dev.is_default {
                Rgba8::new(
                    self.accent.r,
                    self.accent.g,
                    self.accent.b,
                    if hover { 195 } else { 158 },
                )
            } else if hover {
                Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 64)
            } else {
                ink.button_fill
            };
            let fg = if dev.is_default {
                Rgba8::new(255, 255, 255, 250)
            } else {
                ink.primary
            };
            self.fill_rounded_rect(chip, 8.0, fill, ink.button_border);
            let lbl = self.truncate_text(&dev.name, chip.width - 14.0, 10.5, Weight::SEMIBOLD);
            let lw = self.measure_text(&lbl, 10.5, Weight::SEMIBOLD);
            self.draw_text(
                &lbl,
                chip.center_x() - lw * 0.5,
                chip.center_y() - 7.0,
                10.5,
                14.0,
                Weight::SEMIBOLD,
                fg,
            );
        }

        if model.app_sessions.is_empty() {
            let msg = "No active app audio streams — play audio in any app to mix";
            let clipped = self.truncate_text(msg, c.width - 16.0, 11.0, Weight::NORMAL);
            let mw = self.measure_text(&clipped, 11.0, Weight::NORMAL);
            self.draw_text(
                &clipped,
                c.center_x() - mw * 0.5,
                c.center_y() + 26.0,
                11.0,
                15.0,
                Weight::NORMAL,
                ink.muted,
            );
            return;
        }

        for (i, sess) in model.app_sessions.iter().take(4).enumerate() {
            let row = sub.rows[i];
            let mute_r = sub.row_mutes[i];
            let slider_r = sub.row_sliders[i];
            self.fill_rounded_rect(
                row,
                9.0,
                if ink.dark_backdrop {
                    Rgba8::new(255, 255, 255, 16)
                } else {
                    Rgba8::new(0, 0, 0, 12)
                },
                ink.button_border,
            );
            let name = self.truncate_text(&sess.name, 112.0, 11.0, Weight::SEMIBOLD);
            self.draw_text(
                &name,
                row.x + 10.0,
                row.center_y() - 7.5,
                11.0,
                15.0,
                Weight::SEMIBOLD,
                ink.primary,
            );
            self.draw_icon_speaker(
                mute_r.center_x(),
                mute_r.center_y(),
                12.0,
                sess.muted,
                if sess.muted { APPLE_RED } else { ink.secondary },
            );
            self.draw_thumb_slider(
                slider_r,
                if sess.muted { 0.0 } else { sess.volume },
                self.accent,
                ink,
            );
            let pct = if sess.muted {
                "0%".to_string()
            } else {
                format!("{}%", (sess.volume * 100.0).round() as u32)
            };
            let pw = self.measure_text(&pct, 10.0, Weight::SEMIBOLD);
            self.draw_text(
                &pct,
                row.right() - 8.0 - pw,
                row.center_y() - 6.8,
                10.0,
                13.5,
                Weight::SEMIBOLD,
                ink.secondary,
            );
        }
    }

    // ------------------------------------------------------------------------
    // Tab 4: Focus (WinOrbit Circular Ring + 3 Modes + Start/Reset/-/+ )
    // ------------------------------------------------------------------------

    fn draw_tab_focus(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let fl = metrics.focus_layout(panel);
        let s = clock::strings(model.locale);
        let focus = &model.focus;
        let ink = model.ink;

        // Left: Large circular progress ring
        let track_col = if ink.dark_backdrop {
            Rgba8::new(255, 255, 255, 28)
        } else {
            Rgba8::new(0, 0, 0, 22)
        };
        let ring_col = if focus.running {
            self.accent
        } else {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 200)
        };
        let frac = if focus.running || focus.progress() > 0.001 {
            focus.progress().max(0.03)
        } else {
            1.0
        };
        self.draw_ring(
            fl.ring_rect.center_x(),
            fl.ring_rect.center_y(),
            fl.ring_rect.width * 0.5 - 6.0,
            6.5,
            frac,
            track_col,
            ring_col,
        );

        let big_time = focus.formatted_display();
        let btw = self.measure_text(&big_time, 26.0, Weight::SEMIBOLD);
        self.draw_text(
            &big_time,
            fl.ring_rect.center_x() - btw * 0.5,
            fl.ring_rect.center_y() - 20.0,
            26.0,
            30.0,
            Weight::SEMIBOLD,
            ink.primary,
        );
        let mode_lbl = match focus.mode {
            FocusMode::Focus => s.mode_focus,
            FocusMode::Countdown => s.mode_countdown,
            FocusMode::Stopwatch => s.mode_stopwatch,
        };
        let mlw = self.measure_text(mode_lbl, 11.0, Weight::NORMAL);
        self.draw_text(
            mode_lbl,
            fl.ring_rect.center_x() - mlw * 0.5,
            fl.ring_rect.center_y() + 14.0,
            11.0,
            15.0,
            Weight::NORMAL,
            ink.secondary,
        );

        // Right: Mode segmented control (Focus | Countdown | Stopwatch)
        let seg_track = if ink.dark_backdrop {
            Rgba8::new(255, 255, 255, 16)
        } else {
            Rgba8::new(0, 0, 0, 14)
        };
        self.fill_rounded_rect(fl.mode_track, 10.0, seg_track, Rgba8::new(0, 0, 0, 0));

        let mode_names = [s.mode_focus, s.mode_countdown, s.mode_stopwatch];
        for (i, mode) in FocusMode::ALL.iter().enumerate() {
            let r = fl.mode_tabs[i];
            let active = *mode == focus.mode;
            let hover = model.hover == HoverItem::FocusModeTab(i);
            if active {
                self.fill_rounded_rect(
                    r,
                    8.0,
                    if ink.dark_backdrop {
                        Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 84)
                    } else {
                        Rgba8::new(255, 255, 255, 200)
                    },
                    ink.button_border,
                );
            } else if hover {
                self.fill_rounded_rect(r, 8.0, ink.button_fill, Rgba8::new(0, 0, 0, 0));
            }
            let lbl = self.truncate_text(mode_names[i], r.width - 6.0, 11.0, Weight::SEMIBOLD);
            let tw = self.measure_text(
                &lbl,
                11.0,
                if active {
                    Weight::SEMIBOLD
                } else {
                    Weight::NORMAL
                },
            );
            self.draw_text(
                &lbl,
                r.center_x() - tw * 0.5,
                r.center_y() - 7.5,
                11.0,
                15.0,
                if active {
                    Weight::SEMIBOLD
                } else {
                    Weight::NORMAL
                },
                if active { ink.primary } else { ink.secondary },
            );
        }

        // Start/Pause + Reset + (-) + (+)
        let start_bg = if focus.running {
            APPLE_ORANGE
        } else {
            self.accent
        };
        self.fill_rounded_rect(
            fl.start_pause_btn,
            11.0,
            if model.hover == HoverItem::FocusStart {
                Rgba8::new(
                    start_bg.r.saturating_add(14),
                    start_bg.g.saturating_add(14),
                    start_bg.b.saturating_add(14),
                    250,
                )
            } else {
                start_bg
            },
            Rgba8::new(255, 255, 255, 50),
        );
        let start_lbl = if focus.running { s.pause } else { s.start };
        let slw = self.measure_text(start_lbl, 12.5, Weight::SEMIBOLD);
        self.draw_text(
            start_lbl,
            fl.start_pause_btn.center_x() - slw * 0.5,
            fl.start_pause_btn.center_y() - 8.2,
            12.5,
            16.5,
            Weight::SEMIBOLD,
            Rgba8::new(255, 255, 255, 250),
        );

        let draw_secondary = |this: &mut Self, rect: RectF, label: &str, hover: bool| {
            let bg = if hover {
                if ink.dark_backdrop {
                    Rgba8::new(255, 255, 255, 42)
                } else {
                    Rgba8::new(0, 0, 0, 28)
                }
            } else {
                ink.button_fill
            };
            this.fill_rounded_rect(rect, 11.0, bg, ink.button_border);
            let w = this.measure_text(label, 12.5, Weight::SEMIBOLD);
            this.draw_text(
                label,
                rect.center_x() - w * 0.5,
                rect.center_y() - 8.2,
                12.5,
                16.5,
                Weight::SEMIBOLD,
                ink.primary,
            );
        };
        draw_secondary(
            self,
            fl.reset_btn,
            s.reset,
            model.hover == HoverItem::FocusReset,
        );
        if focus.mode != FocusMode::Stopwatch {
            draw_secondary(
                self,
                fl.minus_btn,
                "−",
                model.hover == HoverItem::FocusMinus,
            );
            draw_secondary(self, fl.plus_btn, "+", model.hover == HoverItem::FocusPlus);
        }

        // Daily status subtitle
        let status = if focus.completed_blocks == 0 {
            s.focus_none_today.to_string()
        } else {
            format!("{} {}", focus.completed_blocks, s.focus_done_today)
        };
        let status_clip = self.truncate_text(&status, fl.mode_track.width, 11.0, Weight::NORMAL);
        self.draw_text(
            &status_clip,
            fl.mode_track.x,
            fl.start_pause_btn.bottom() + 18.0,
            11.0,
            15.0,
            Weight::NORMAL,
            ink.secondary,
        );
    }

    // ------------------------------------------------------------------------
    // Tab 5: Calendar (WinOrbit Today Summary + Interactive 6×7 Month Grid)
    // ------------------------------------------------------------------------

    fn draw_tab_calendar(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let cal_l = metrics.calendar_layout(panel);
        let s = clock::strings(model.locale);
        let cal = &model.calendar;
        let ink = model.ink;

        // Left pane: TODAY badge, huge day number, month/year, week/ordinal, live clock
        let today_hdr = format!("{} · {}", s.today, model.clock.short_date.to_uppercase());
        let today_clip =
            self.truncate_text(&today_hdr, cal_l.left_pane.width, 10.0, Weight::SEMIBOLD);
        self.draw_text(
            &today_clip,
            cal_l.left_pane.x,
            cal_l.left_pane.y + 4.0,
            10.0,
            14.0,
            Weight::SEMIBOLD,
            APPLE_TEAL,
        );

        let day_str = format!("{}", cal.today_day);
        self.draw_text(
            &day_str,
            cal_l.left_pane.x,
            cal_l.left_pane.y + 22.0,
            40.0,
            44.0,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let month_label = clock::month_year_label(model.locale, cal.today_year, cal.today_month);
        self.draw_text(
            &month_label,
            cal_l.left_pane.x,
            cal_l.left_pane.y + 72.0,
            13.0,
            17.0,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let meta = format!("Week {} · day {}", cal.iso_week, cal.day_of_year);
        self.draw_text(
            &meta,
            cal_l.left_pane.x,
            cal_l.left_pane.y + 92.0,
            11.0,
            15.0,
            Weight::NORMAL,
            ink.secondary,
        );

        // Selected day's local events + "+ Paste Event" button on bottom-left
        let sel_key = format!(
            "{:04}-{:02}-{:02}",
            cal.selected_year, cal.selected_month, cal.selected_day
        );
        let day_events: Vec<&CalendarEvent> = model
            .calendar_events
            .iter()
            .filter(|e| e.date == sel_key)
            .take(2)
            .collect();
        let ev_top = cal_l.left_pane.y + 114.0;
        if day_events.is_empty() {
            self.draw_text(
                &model.clock.time_hms,
                cal_l.left_pane.x,
                ev_top + 6.0,
                15.0,
                19.0,
                Weight::SEMIBOLD,
                ink.primary,
            );
        } else {
            for (idx, ev) in day_events.iter().enumerate() {
                let ey = ev_top + idx as f32 * 24.0;
                self.fill_rounded_rect(
                    RectF::new(cal_l.left_pane.x, ey + 2.0, 2.5, 16.0),
                    1.2,
                    self.accent,
                    Rgba8::new(0, 0, 0, 0),
                );
                let line = format!("{} {}", ev.time, ev.title);
                let clip =
                    self.truncate_text(&line, cal_l.left_pane.width - 10.0, 10.5, Weight::NORMAL);
                self.draw_text(
                    &clip,
                    cal_l.left_pane.x + 8.0,
                    ey + 2.0,
                    10.5,
                    14.5,
                    Weight::NORMAL,
                    ink.primary,
                );
            }
        }

        let add_bg = if model.hover == HoverItem::CalAddEvent {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 85)
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(cal_l.add_event_btn, 8.0, add_bg, ink.button_border);
        let add_lbl = "+ Paste / Drop .ics";
        let alw = self.measure_text(add_lbl, 10.0, Weight::SEMIBOLD);
        self.draw_text(
            add_lbl,
            cal_l.add_event_btn.center_x() - alw * 0.5,
            cal_l.add_event_btn.center_y() - 6.8,
            10.0,
            13.5,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        // Right pane: Month header + < > arrows
        let view_title = clock::month_year_label(model.locale, cal.view_year, cal.view_month);
        self.draw_text(
            &view_title,
            cal_l.grid_pane.x + 6.0,
            cal_l.grid_pane.y + 3.0,
            13.0,
            17.0,
            Weight::SEMIBOLD,
            ink.primary,
        );

        if model.hover == HoverItem::CalPrev {
            self.fill_rounded_rect(
                cal_l.prev_month_btn,
                7.0,
                ink.button_fill,
                Rgba8::new(0, 0, 0, 0),
            );
        }
        self.draw_icon_chevron_left(
            cal_l.prev_month_btn.center_x(),
            cal_l.prev_month_btn.center_y(),
            ink.secondary,
        );

        if model.hover == HoverItem::CalNext {
            self.fill_rounded_rect(
                cal_l.next_month_btn,
                7.0,
                ink.button_fill,
                Rgba8::new(0, 0, 0, 0),
            );
        }
        self.draw_icon_chevron_right(
            cal_l.next_month_btn.center_x(),
            cal_l.next_month_btn.center_y(),
            ink.secondary,
        );

        // Weekday header initials
        let weekdays = clock::weekday_initials(model.locale);
        let col_w = cal_l.grid_pane.width / 7.0;
        for (col, wd) in weekdays.iter().enumerate() {
            let ww = self.measure_text(wd, 10.0, Weight::SEMIBOLD);
            self.draw_text(
                wd,
                cal_l.grid_pane.x + col as f32 * col_w + (col_w - ww) * 0.5,
                cal_l.grid_pane.y + 26.0,
                10.0,
                13.5,
                Weight::SEMIBOLD,
                ink.muted,
            );
        }

        // 42 day cells
        let cells = cal.month_grid();
        for (i, cell) in cells.iter().enumerate() {
            let rect = cal_l.day_cells[i];
            let hover = model.hover == HoverItem::CalDay(i);
            if cell.is_today {
                self.fill_circle(rect.center_x(), rect.center_y(), 11.0, APPLE_TEAL);
            } else if cell.is_selected {
                self.fill_circle(
                    rect.center_x(),
                    rect.center_y(),
                    11.0,
                    Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 95),
                );
            } else if hover {
                self.fill_circle(rect.center_x(), rect.center_y(), 11.0, ink.button_fill);
            }

            let num = format!("{}", cell.day);
            let weight = if cell.is_today || cell.is_selected {
                Weight::SEMIBOLD
            } else {
                Weight::NORMAL
            };
            let color = if cell.is_today {
                Rgba8::new(12, 16, 22, 248)
            } else if cell.in_month {
                ink.primary
            } else {
                ink.muted
            };
            let nw = self.measure_text(&num, 11.0, weight);
            self.draw_text(
                &num,
                rect.center_x() - nw * 0.5,
                rect.center_y() - 7.5,
                11.0,
                14.5,
                weight,
                color,
            );
        }
    }

    // ------------------------------------------------------------------------
    // Tab 6: Quick Notes (Persisted Local Checklist)
    // ------------------------------------------------------------------------

    fn draw_tab_notes(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let nl = metrics.notes_layout(panel);
        let c = metrics.content_area(panel);
        let s = clock::strings(model.locale);
        let ink = model.ink;

        let hdr = format!("{} ({})", s.tab_notes, model.notes.len());
        self.draw_text(
            &hdr,
            c.x,
            c.y + 3.0,
            12.5,
            16.5,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let add_bg = if model.hover == HoverItem::NoteAddClip {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 85)
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(nl.add_from_clip_btn, 8.0, add_bg, ink.button_border);
        let aw = self.measure_text("+ Paste", 10.5, Weight::SEMIBOLD);
        self.draw_text(
            "+ Paste",
            nl.add_from_clip_btn.center_x() - aw * 0.5,
            nl.add_from_clip_btn.center_y() - 7.0,
            10.5,
            14.0,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let clr_bg = if model.hover == HoverItem::NoteClearDone {
            Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 70)
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(nl.clear_done_btn, 8.0, clr_bg, ink.button_border);
        let cw = self.measure_text("Clear Done", 10.0, Weight::SEMIBOLD);
        self.draw_text(
            "Clear Done",
            nl.clear_done_btn.center_x() - cw * 0.5,
            nl.clear_done_btn.center_y() - 6.8,
            10.0,
            13.5,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        if model.notes.is_empty() {
            let msg = "No notes yet — copy text and click + Paste";
            let mw = self.measure_text(msg, 12.0, Weight::NORMAL);
            self.draw_text(
                msg,
                c.center_x() - mw * 0.5,
                c.center_y() + 6.0,
                12.0,
                16.0,
                Weight::NORMAL,
                ink.muted,
            );
            return;
        }

        for (i, note) in model.notes.iter().take(5).enumerate() {
            let row = nl.rows[i];
            let del = nl.delete_btns[i];
            let hover_row = model.hover == HoverItem::NoteRow(i);
            let hover_del = model.hover == HoverItem::NoteDelete(i);
            let fill = if hover_row {
                Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 58)
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 16)
            } else {
                Rgba8::new(0, 0, 0, 12)
            };
            self.fill_rounded_rect(row, 9.0, fill, ink.button_border);

            let cx = row.x + 16.0;
            let cy = row.center_y();
            if note.done {
                self.fill_circle(cx, cy, 7.5, self.accent);
                self.draw_lucide(
                    LucideIcon::Check,
                    cx,
                    cy,
                    10.5,
                    Rgba8::new(255, 255, 255, 250),
                );
            } else {
                self.draw_ring(cx, cy, 6.5, 1.4, 1.0, ink.secondary, ink.secondary);
            }

            let max_w = (del.x - 10.0 - (row.x + 32.0)).max(80.0);
            let txt = self.truncate_text(&note.text, max_w, 11.5, Weight::NORMAL);
            self.draw_text(
                &txt,
                row.x + 32.0,
                cy - 7.8,
                11.5,
                15.5,
                Weight::NORMAL,
                if note.done { ink.muted } else { ink.primary },
            );

            if hover_del {
                self.fill_circle(
                    del.center_x(),
                    del.center_y(),
                    9.0,
                    Rgba8::new(255, 69, 58, 95),
                );
            }
            self.draw_icon_close(
                del.center_x(),
                del.center_y(),
                if hover_del { APPLE_RED } else { ink.muted },
            );
        }
    }

    // ------------------------------------------------------------------------
    // Tab 7: Clipboard History
    // ------------------------------------------------------------------------

    fn draw_tab_clipboard(
        &mut self,
        panel: RectF,
        metrics: &NotchMetrics,
        model: &ExpandedUiModel,
    ) {
        let cl = metrics.clipboard_layout(panel);
        let c = metrics.content_area(panel);
        let s = clock::strings(model.locale);
        let ink = model.ink;

        let hdr = format!("{} ({})", s.tab_clipboard, model.clipboard.items.len());
        self.draw_text(
            &hdr,
            c.x,
            c.y + 3.0,
            12.5,
            16.5,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let clear_bg = if model.hover == HoverItem::ClipClear {
            if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 40)
            } else {
                Rgba8::new(0, 0, 0, 26)
            }
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(cl.clear_btn, 8.0, clear_bg, ink.button_border);
        let cw = self.measure_text(s.clear, 10.5, Weight::SEMIBOLD);
        self.draw_text(
            s.clear,
            cl.clear_btn.center_x() - cw * 0.5,
            cl.clear_btn.center_y() - 7.0,
            10.5,
            14.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        if model.clipboard.items.is_empty() {
            let ew = self.measure_text(s.clipboard_empty, 13.0, Weight::SEMIBOLD);
            self.draw_text(
                s.clipboard_empty,
                c.center_x() - ew * 0.5,
                c.center_y() - 4.0,
                13.0,
                17.0,
                Weight::SEMIBOLD,
                ink.primary,
            );
            let hw = self.measure_text(s.clipboard_hint, 11.0, Weight::NORMAL);
            self.draw_text(
                s.clipboard_hint,
                c.center_x() - hw * 0.5,
                c.center_y() + 18.0,
                11.0,
                15.0,
                Weight::NORMAL,
                ink.muted,
            );
            return;
        }

        for (i, entry) in model.clipboard.items.iter().take(5).enumerate() {
            let row = cl.rows[i];
            let hover = model.hover == HoverItem::ClipRow(i);
            let fill = if hover {
                if ink.dark_backdrop {
                    Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 70)
                } else {
                    Rgba8::new(0, 0, 0, 22)
                }
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 16)
            } else {
                Rgba8::new(0, 0, 0, 12)
            };
            let border = if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 26)
            } else {
                Rgba8::new(0, 0, 0, 20)
            };
            self.fill_rounded_rect(row, 9.0, fill, border);

            let tw = self.measure_text(&entry.time_label, 10.0, Weight::NORMAL);
            let max_w = (row.width - tw - 28.0).max(80.0);
            let preview = self.truncate_text(&entry.preview, max_w, 11.5, Weight::NORMAL);
            self.draw_text(
                &preview,
                row.x + 11.0,
                row.center_y() - 7.8,
                11.5,
                15.5,
                Weight::NORMAL,
                ink.primary,
            );
            self.draw_text(
                &entry.time_label,
                row.right() - 10.0 - tw,
                row.center_y() - 6.8,
                10.0,
                13.5,
                Weight::NORMAL,
                ink.muted,
            );
        }
    }

    // ------------------------------------------------------------------------
    // Tab 7: File Shelf (Drag-and-Drop Temporary Parking)
    // ------------------------------------------------------------------------

    fn draw_tab_shelf(&mut self, panel: RectF, metrics: &NotchMetrics, model: &ExpandedUiModel) {
        let sl = metrics.shelf_layout(panel);
        let c = metrics.content_area(panel);
        let s = clock::strings(model.locale);
        let ink = model.ink;

        let hdr = format!("{} ({})", s.tab_shelf, model.shelf.items.len());
        self.draw_text(
            &hdr,
            c.x,
            c.y + 3.0,
            12.5,
            16.5,
            Weight::SEMIBOLD,
            ink.primary,
        );

        let clear_bg = if model.hover == HoverItem::ShelfClear {
            if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 40)
            } else {
                Rgba8::new(0, 0, 0, 26)
            }
        } else {
            ink.button_fill
        };
        self.fill_rounded_rect(sl.clear_btn, 8.0, clear_bg, ink.button_border);
        let cw = self.measure_text(s.clear, 10.5, Weight::SEMIBOLD);
        self.draw_text(
            s.clear,
            sl.clear_btn.center_x() - cw * 0.5,
            sl.clear_btn.center_y() - 7.0,
            10.5,
            14.0,
            Weight::SEMIBOLD,
            ink.secondary,
        );

        if model.shelf.items.is_empty() {
            self.fill_rounded_rect(
                sl.drop_zone,
                14.0,
                if ink.dark_backdrop {
                    Rgba8::new(255, 255, 255, 10)
                } else {
                    Rgba8::new(0, 0, 0, 10)
                },
                if ink.dark_backdrop {
                    Rgba8::new(255, 255, 255, 36)
                } else {
                    Rgba8::new(0, 0, 0, 26)
                },
            );
            let ew = self.measure_text(s.shelf_empty, 13.0, Weight::SEMIBOLD);
            self.draw_text(
                s.shelf_empty,
                sl.drop_zone.center_x() - ew * 0.5,
                sl.drop_zone.center_y() - 16.0,
                13.0,
                17.0,
                Weight::SEMIBOLD,
                ink.primary,
            );
            let hw = self.measure_text(s.shelf_hint, 11.0, Weight::NORMAL);
            self.draw_text(
                s.shelf_hint,
                sl.drop_zone.center_x() - hw * 0.5,
                sl.drop_zone.center_y() + 6.0,
                11.0,
                15.0,
                Weight::NORMAL,
                ink.muted,
            );
            return;
        }

        for (i, item) in model.shelf.items.iter().take(4).enumerate() {
            let row = sl.rows[i];
            let rem = sl.remove_btns[i];
            let hover_row = model.hover == HoverItem::ShelfRow(i);
            let hover_rem = model.hover == HoverItem::ShelfRemove(i);

            let fill = if hover_row {
                if ink.dark_backdrop {
                    Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 68)
                } else {
                    Rgba8::new(0, 0, 0, 20)
                }
            } else if ink.dark_backdrop {
                Rgba8::new(255, 255, 255, 16)
            } else {
                Rgba8::new(0, 0, 0, 12)
            };
            self.fill_rounded_rect(
                row,
                10.0,
                fill,
                if ink.dark_backdrop {
                    Rgba8::new(255, 255, 255, 26)
                } else {
                    Rgba8::new(0, 0, 0, 20)
                },
            );

            // Extension badge pill
            let badge = RectF::new(row.x + 8.0, row.center_y() - 11.0, 40.0, 22.0);
            self.fill_rounded_rect(
                badge,
                6.0,
                Rgba8::new(self.accent.r, self.accent.g, self.accent.b, 75),
                Rgba8::new(0, 0, 0, 0),
            );
            let ext_short = self.truncate_text(&item.ext, 34.0, 9.5, Weight::SEMIBOLD);
            let ew = self.measure_text(&ext_short, 9.5, Weight::SEMIBOLD);
            self.draw_text(
                &ext_short,
                badge.center_x() - ew * 0.5,
                badge.center_y() - 6.5,
                9.5,
                13.0,
                Weight::SEMIBOLD,
                ink.primary,
            );

            let sz_w = self.measure_text(&item.size_label, 10.5, Weight::NORMAL);
            let name_x = badge.right() + 10.0;
            let name_max = (rem.x - sz_w - 16.0 - name_x).max(60.0);
            let name = self.truncate_text(&item.name, name_max, 12.0, Weight::SEMIBOLD);
            self.draw_text(
                &name,
                name_x,
                row.center_y() - 8.0,
                12.0,
                16.0,
                Weight::SEMIBOLD,
                ink.primary,
            );
            self.draw_text(
                &item.size_label,
                rem.x - 10.0 - sz_w,
                row.center_y() - 7.2,
                10.5,
                14.0,
                Weight::NORMAL,
                ink.secondary,
            );

            if hover_rem {
                self.fill_circle(
                    rem.center_x(),
                    rem.center_y(),
                    10.0,
                    Rgba8::new(255, 69, 58, 95),
                );
            }
            self.draw_icon_close(
                rem.center_x(),
                rem.center_y(),
                if hover_rem { APPLE_RED } else { ink.muted },
            );
        }
    }

    // ------------------------------------------------------------------------
    // Shared UI Components (Thumb Slider, Sparkline, Equalizer, Artwork)
    // ------------------------------------------------------------------------

    fn draw_thumb_slider(&mut self, rect: RectF, frac: f32, accent: Rgba8, ink: InkPalette) {
        let cy = rect.center_y();
        let track_h = 4.5;
        let track = RectF::new(rect.x, cy - track_h * 0.5, rect.width, track_h);
        let track_bg = if ink.dark_backdrop {
            Rgba8::new(255, 255, 255, 38)
        } else {
            Rgba8::new(0, 0, 0, 28)
        };
        let clamped = frac.clamp(0.0, 1.0);
        self.draw_progress_bar(track, clamped, track_bg, accent);

        let knob_x = rect.x + clamped * rect.width;
        self.fill_circle(knob_x, cy, 7.0, Rgba8::new(245, 247, 255, 245));
        self.fill_circle(knob_x, cy, 3.0, accent);
    }

    fn draw_sparkline(&mut self, rect: RectF, samples: &[u8], col: Rgba8) {
        if samples.len() < 2 {
            return;
        }
        // Subtle baseline
        self.draw_segment(
            rect.x,
            rect.bottom(),
            rect.right(),
            rect.bottom(),
            1.0,
            Rgba8::new(col.r, col.g, col.b, 55),
        );
        let step_x = rect.width / (samples.len() - 1) as f32;
        for i in 0..samples.len() - 1 {
            let v0 = (samples[i] as f32 / 100.0).clamp(0.0, 1.0);
            let v1 = (samples[i + 1] as f32 / 100.0).clamp(0.0, 1.0);
            let x0 = rect.x + i as f32 * step_x;
            let y0 = rect.bottom() - v0 * rect.height;
            let x1 = rect.x + (i + 1) as f32 * step_x;
            let y1 = rect.bottom() - v1 * rect.height;
            self.draw_segment(x0, y0, x1, y1, 1.7, col);
        }
    }

    fn draw_progress_bar(&mut self, rect: RectF, frac: f32, track: Rgba8, fill: Rgba8) {
        let r = rect.height * 0.5;
        self.fill_rounded_rect(rect, r, track, Rgba8::new(0, 0, 0, 0));
        let fw = (rect.width * frac.clamp(0.0, 1.0)).max(0.0);
        if fw >= 2.0 {
            self.fill_rounded_rect(
                RectF::new(rect.x, rect.y, fw.max(rect.height), rect.height),
                r,
                fill,
                Rgba8::new(0, 0, 0, 0),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_equalizer(
        &mut self,
        x: f32,
        cy: f32,
        max_h: f32,
        playing: bool,
        audio_level: f32,
        phase: u32,
        active_col: Rgba8,
        idle_col: Rgba8,
    ) {
        let bar_w = 2.6;
        let gap = 2.8;
        let t = phase as f32 * 0.45;
        let col = if playing { active_col } else { idle_col };
        let base_amp = if playing {
            (0.28 + audio_level * 0.72).clamp(0.28, 1.0)
        } else {
            0.22
        };

        for i in 0..4 {
            let wave = if playing {
                let s = (t + i as f32 * 1.35).sin() * 0.5 + 0.5;
                (0.24 + s * 0.76) * base_amp
            } else {
                0.22
            };
            let h = (max_h * wave).max(3.0);
            let bx = x + i as f32 * (bar_w + gap);
            self.fill_rounded_rect(
                RectF::new(bx, cy - h * 0.5, bar_w, h),
                bar_w * 0.5,
                col,
                Rgba8::new(0, 0, 0, 0),
            );
        }
    }

    fn draw_artwork_or_note(
        &mut self,
        rect: RectF,
        radius: f32,
        art: Option<&Arc<ArtworkImage>>,
        ink: InkPalette,
    ) {
        if let Some(img) = art
            && img.width > 0
            && img.height > 0
            && img.rgba.len() >= (img.width * img.height * 4) as usize
        {
            self.blit_rounded_image(rect, radius, img);
            self.fill_rounded_rect(
                rect,
                radius,
                Rgba8::new(0, 0, 0, 0),
                Rgba8::new(255, 255, 255, 42),
            );
            return;
        }
        self.fill_rounded_rect(rect, radius, ink.button_fill, ink.button_border);
        self.draw_icon_note(
            rect.center_x(),
            rect.center_y(),
            rect.width * 0.44,
            ink.secondary,
        );
    }

    fn blit_rounded_image(&mut self, rect: RectF, radius_pt: f32, img: &ArtworkImage) {
        let s = self.scale;
        let x0 = (rect.x * s).floor().max(0.0) as u32;
        let y0 = (rect.y * s).floor().max(0.0) as u32;
        let x1 = (rect.right() * s).ceil().min(self.width as f32) as u32;
        let y1 = (rect.bottom() * s).ceil().min(self.height as f32) as u32;

        let cx = rect.center_x() * s;
        let cy = rect.center_y() * s;
        let hx = rect.width * 0.5 * s;
        let hy = rect.height * 0.5 * s;
        let r = radius_pt.min(rect.width * 0.5).min(rect.height * 0.5) * s;

        let dst_w = (rect.width * s).max(1.0);
        let dst_h = (rect.height * s).max(1.0);
        // 2×2 supersampling when downscaling strongly (e.g. 192px -> 20px collapsed thumb),
        // combined with smooth bilinear interpolation for razor-sharp retina album covers.
        let supersample = (img.width as f32 / dst_w) > 1.8;

        for y in y0..y1 {
            for x in x0..x1 {
                let qx = (x as f32 + 0.5 - cx).abs() - hx + r;
                let qy = (y as f32 + 0.5 - cy).abs() - hy + r;
                let d =
                    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let sampled = if supersample {
                    let mut acc = [0.0f32; 4];
                    for oy in [0.25f32, 0.75] {
                        let v = ((y as f32 + oy - rect.y * s) / dst_h).clamp(0.0, 1.0);
                        for ox in [0.25f32, 0.75] {
                            let u = ((x as f32 + ox - rect.x * s) / dst_w).clamp(0.0, 1.0);
                            let px = sample_bilinear(img, u, v);
                            for c in 0..4 {
                                acc[c] += px[c];
                            }
                        }
                    }
                    Rgba8::new(
                        (acc[0] * 0.25).round().clamp(0.0, 255.0) as u8,
                        (acc[1] * 0.25).round().clamp(0.0, 255.0) as u8,
                        (acc[2] * 0.25).round().clamp(0.0, 255.0) as u8,
                        ((acc[3] * 0.25) * cov).round().clamp(0.0, 255.0) as u8,
                    )
                } else {
                    let u = ((x as f32 + 0.5 - rect.x * s) / dst_w).clamp(0.0, 1.0);
                    let v = ((y as f32 + 0.5 - rect.y * s) / dst_h).clamp(0.0, 1.0);
                    let px = sample_bilinear(img, u, v);
                    Rgba8::new(
                        px[0].round().clamp(0.0, 255.0) as u8,
                        px[1].round().clamp(0.0, 255.0) as u8,
                        px[2].round().clamp(0.0, 255.0) as u8,
                        (px[3] * cov).round().clamp(0.0, 255.0) as u8,
                    )
                };
                blend_premul(&mut self.pixels, self.width, x, y, sampled);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Authentic Lucide SVG Icons (`resvg` + `tiny-skia`, cached per size & tint)
    // ------------------------------------------------------------------------

    fn draw_lucide(&mut self, icon: LucideIcon, cx_pt: f32, cy_pt: f32, size_pt: f32, col: Rgba8) {
        if col.a == 0 {
            return;
        }
        let size_px = (size_pt * self.scale).round().clamp(8.0, 128.0) as u32;
        let stroke = if size_pt <= 14.0 { 2.0 } else { 1.85 };
        let Some(bmp) = self.lucide.get_or_render(icon, size_px, col, stroke) else {
            return;
        };
        let ox = (cx_pt * self.scale - bmp.width as f32 * 0.5).round() as i32;
        let oy = (cy_pt * self.scale - bmp.height as f32 * 0.5).round() as i32;
        let dst_w = self.width as i32;
        let dst_h = self.height as i32;
        let pixels = &mut self.pixels;

        for sy in 0..bmp.height {
            let py = oy + sy as i32;
            if py < 0 || py >= dst_h {
                continue;
            }
            for sx in 0..bmp.width {
                let px = ox + sx as i32;
                if px < 0 || px >= dst_w {
                    continue;
                }
                let s_idx = ((sy * bmp.width + sx) * 4) as usize;
                let sa_u8 = bmp.premul_rgba[s_idx + 3];
                if sa_u8 == 0 {
                    continue;
                }
                let d_idx = ((py as u32 * self.width + px as u32) * 4) as usize;
                let sa = sa_u8 as f32 / 255.0;
                let inv = 1.0 - sa;
                let sr = bmp.premul_rgba[s_idx] as f32 / 255.0;
                let sg = bmp.premul_rgba[s_idx + 1] as f32 / 255.0;
                let sb = bmp.premul_rgba[s_idx + 2] as f32 / 255.0;

                let dr = pixels[d_idx] as f32 / 255.0;
                let dg = pixels[d_idx + 1] as f32 / 255.0;
                let db = pixels[d_idx + 2] as f32 / 255.0;
                let da = pixels[d_idx + 3] as f32 / 255.0;

                pixels[d_idx] = ((sr + dr * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[d_idx + 1] = ((sg + dg * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[d_idx + 2] = ((sb + db * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[d_idx + 3] = ((sa + da * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }

    fn draw_tab_icon(&mut self, tab: NotchTab, cx: f32, cy: f32, col: Rgba8) {
        let icon = match tab {
            NotchTab::Media => LucideIcon::Music,
            NotchTab::System => LucideIcon::Cpu,
            NotchTab::Controls => LucideIcon::SlidersHorizontal,
            NotchTab::Focus => LucideIcon::Timer,
            NotchTab::Calendar => LucideIcon::Calendar,
            NotchTab::Notes => LucideIcon::StickyNote,
            NotchTab::Clipboard => LucideIcon::ClipboardList,
            NotchTab::Shelf => LucideIcon::Inbox,
        };
        self.draw_lucide(icon, cx, cy, 15.5, col);
    }

    fn draw_icon_note(&mut self, cx: f32, cy: f32, size: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Music, cx, cy, size.max(12.0), col);
    }

    fn draw_icon_pin(&mut self, cx: f32, cy: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Pin, cx, cy, 14.5, col);
    }

    fn draw_icon_glass(&mut self, cx: f32, cy: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Sparkles, cx, cy, 14.5, col);
    }

    fn draw_icon_chevron_up(&mut self, cx: f32, cy: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::ChevronUp, cx, cy, 15.5, col);
    }

    fn draw_icon_chevron_left(&mut self, cx: f32, cy: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::ChevronLeft, cx, cy, 14.5, col);
    }

    fn draw_icon_chevron_right(&mut self, cx: f32, cy: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::ChevronRight, cx, cy, 14.5, col);
    }

    fn draw_icon_close(&mut self, cx: f32, cy: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Close, cx, cy, 13.0, col);
    }

    fn draw_icon_play(&mut self, cx: f32, cy: f32, size: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Play, cx, cy, size + 2.0, col);
    }

    fn draw_icon_pause(&mut self, cx: f32, cy: f32, size: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Pause, cx, cy, size + 2.0, col);
    }

    fn draw_icon_prev(&mut self, cx: f32, cy: f32, size: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::SkipBack, cx, cy, size + 3.0, col);
    }

    fn draw_icon_next(&mut self, cx: f32, cy: f32, size: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::SkipForward, cx, cy, size + 3.0, col);
    }

    fn draw_icon_speaker(&mut self, cx: f32, cy: f32, size: f32, muted: bool, col: Rgba8) {
        let icon = if muted {
            LucideIcon::VolumeX
        } else {
            LucideIcon::Volume2
        };
        self.draw_lucide(icon, cx, cy, size + 2.5, col);
    }

    fn draw_icon_sun(&mut self, cx: f32, cy: f32, size: f32, col: Rgba8) {
        self.draw_lucide(LucideIcon::Sun, cx, cy, size + 2.5, col);
    }

    // ------------------------------------------------------------------------
    // Primitive Anti-Aliased Rasterizers
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_ring(
        &mut self,
        cx_pt: f32,
        cy_pt: f32,
        r_pt: f32,
        thickness_pt: f32,
        fraction: f32,
        track_col: Rgba8,
        fill_col: Rgba8,
    ) {
        let s = self.scale;
        let cx = cx_pt * s;
        let cy = cy_pt * s;
        let r = r_pt * s;
        let half_t = thickness_pt * 0.5 * s;
        let x0 = (cx - r - half_t - 2.0).floor().max(0.0) as u32;
        let y0 = (cy - r - half_t - 2.0).floor().max(0.0) as u32;
        let x1 = (cx + r + half_t + 2.0).ceil().min(self.width as f32) as u32;
        let y1 = (cy + r + half_t + 2.0).ceil().min(self.height as f32) as u32;

        let sweep = fraction.clamp(0.0, 1.0) * std::f32::consts::TAU;
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let cov = (0.5 - ((dist - r).abs() - half_t)).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let mut ang = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
                if ang < 0.0 {
                    ang += std::f32::consts::TAU;
                }
                let col = if ang <= sweep { fill_col } else { track_col };
                blend_premul(&mut self.pixels, self.width, x, y, scale_alpha(col, cov));
            }
        }
    }

    fn draw_segment(&mut self, ax: f32, ay: f32, bx: f32, by: f32, thickness: f32, col: Rgba8) {
        let s = self.scale;
        let (ax, ay, bx, by) = (ax * s, ay * s, bx * s, by * s);
        let r = thickness * 0.5 * s;
        let x0 = (ax.min(bx) - r - 1.5).floor().max(0.0) as u32;
        let x1 = (ax.max(bx) + r + 1.5).ceil().min(self.width as f32) as u32;
        let y0 = (ay.min(by) - r - 1.5).floor().max(0.0) as u32;
        let y1 = (ay.max(by) + r + 1.5).ceil().min(self.height as f32) as u32;
        let vx = bx - ax;
        let vy = by - ay;
        let len2 = (vx * vx + vy * vy).max(1e-4);

        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as f32 + 0.5 - ax;
                let py = y as f32 + 0.5 - ay;
                let t = ((px * vx + py * vy) / len2).clamp(0.0, 1.0);
                let d = (px - vx * t).hypot(py - vy * t) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    blend_premul(&mut self.pixels, self.width, x, y, scale_alpha(col, cov));
                }
            }
        }
    }

    fn fill_circle(&mut self, cx_pt: f32, cy_pt: f32, r_pt: f32, color: Rgba8) {
        if color.a == 0 {
            return;
        }
        let s = self.scale;
        let cx = cx_pt * s;
        let cy = cy_pt * s;
        let r = r_pt * s;
        let x0 = (cx - r - 1.5).floor().max(0.0) as u32;
        let y0 = (cy - r - 1.5).floor().max(0.0) as u32;
        let x1 = (cx + r + 1.5).ceil().min(self.width as f32) as u32;
        let y1 = (cy + r + 1.5).ceil().min(self.height as f32) as u32;

        for y in y0..y1 {
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - r)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    blend_premul(&mut self.pixels, self.width, x, y, scale_alpha(color, cov));
                }
            }
        }
    }

    fn fill_rounded_rect(&mut self, rect: RectF, radius_pt: f32, fill: Rgba8, border: Rgba8) {
        let s = self.scale;
        let cx = rect.center_x() * s;
        let cy = rect.center_y() * s;
        let hx = rect.width * 0.5 * s;
        let hy = rect.height * 0.5 * s;
        let r = radius_pt.min(rect.width * 0.5).min(rect.height * 0.5) * s;

        let x0 = (cx - hx - 2.0).floor().max(0.0) as u32;
        let y0 = (cy - hy - 2.0).floor().max(0.0) as u32;
        let x1 = (cx + hx + 2.0).ceil().min(self.width as f32) as u32;
        let y1 = (cy + hy + 2.0).ceil().min(self.height as f32) as u32;
        let border_w = (1.0 * s).max(1.0);

        for y in y0..y1 {
            for x in x0..x1 {
                let qx = (x as f32 + 0.5 - cx).abs() - hx + r;
                let qy = (y as f32 + 0.5 - cy).abs() - hy + r;
                let d =
                    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;

                let fill_cov = (0.5 - d).clamp(0.0, 1.0);
                if fill_cov > 0.0 && fill.a > 0 {
                    blend_premul(
                        &mut self.pixels,
                        self.width,
                        x,
                        y,
                        scale_alpha(fill, fill_cov),
                    );
                }
                let inner_cov = (0.5 - (d + border_w)).clamp(0.0, 1.0);
                let ring_cov = (fill_cov - inner_cov).clamp(0.0, 1.0);
                if ring_cov > 0.0 && border.a > 0 {
                    blend_premul(
                        &mut self.pixels,
                        self.width,
                        x,
                        y,
                        scale_alpha(border, ring_cov),
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------------------
    // Typography (`Segoe UI` valid TTF weights 300/400/600/700 + CJK fallback)
    // ------------------------------------------------------------------------

    fn truncate_text(
        &mut self,
        text: &str,
        max_width_pt: f32,
        font_size_pt: f32,
        weight: Weight,
    ) -> String {
        if self.measure_text(text, font_size_pt, weight) <= max_width_pt {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while chars.len() > 1 {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>() + "…";
            if self.measure_text(&candidate, font_size_pt, weight) <= max_width_pt {
                return candidate;
            }
        }
        "…".to_string()
    }

    fn measure_text(&mut self, text: &str, font_size_pt: f32, weight: Weight) -> f32 {
        let s = self.scale;
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size_pt * s, font_size_pt * 1.35 * s),
        );
        buffer.set_size(
            &mut self.font_system,
            Some(self.width as f32),
            Some(self.height as f32),
        );
        let attrs = Attrs::new()
            .family(Family::Name("Segoe UI"))
            .weight(safe_segoe_weight(weight));
        buffer.set_text(&mut self.font_system, text, &attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.font_system, false);

        buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0f32, f32::max)
            / s
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        text: &str,
        x_pt: f32,
        y_pt: f32,
        font_size_pt: f32,
        line_height_pt: f32,
        weight: Weight,
        color: Rgba8,
    ) {
        if color.a == 0 || text.is_empty() {
            return;
        }
        let s = self.scale;
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size_pt * s, line_height_pt * s),
        );
        buffer.set_size(
            &mut self.font_system,
            Some(self.width as f32),
            Some(self.height as f32),
        );
        let attrs = Attrs::new()
            .family(Family::Name("Segoe UI"))
            .weight(safe_segoe_weight(weight));
        buffer.set_text(&mut self.font_system, text, &attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let origin_x = (x_pt * s).round() as i32;
        let origin_y = (y_pt * s).round() as i32;
        let text_color = TextColor::rgba(color.r, color.g, color.b, color.a);
        let width = self.width as i32;
        let height = self.height as i32;
        let pixels = &mut self.pixels;

        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            text_color,
            |gx, gy, _w, _h, c| {
                let px = origin_x + gx;
                let py = origin_y + gy;
                if px < 0 || py < 0 || px >= width || py >= height {
                    return;
                }
                let a = c.a();
                if a == 0 {
                    return;
                }
                blend_premul(
                    pixels,
                    width as u32,
                    px as u32,
                    py as u32,
                    Rgba8::new(c.r(), c.g(), c.b(), a),
                );
            },
        );
    }
}

fn safe_segoe_weight(w: Weight) -> Weight {
    if w == Weight::MEDIUM {
        Weight::SEMIBOLD
    } else {
        w
    }
}

fn format_mmss(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else {
        format!("{hours}h {mins}m")
    }
}

fn format_rate(kbps: f32) -> String {
    if kbps >= 1024.0 {
        format!("{:.1} MB/s", kbps / 1024.0)
    } else if kbps >= 1.0 {
        format!("{:.0} KB/s", kbps)
    } else {
        "0 KB/s".to_string()
    }
}

fn sample_bilinear(img: &ArtworkImage, u: f32, v: f32) -> [f32; 4] {
    let w = img.width.max(1);
    let h = img.height.max(1);
    let fx = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let idx = |x: u32, y: u32| ((y * w + x) * 4) as usize;
    let i00 = idx(x0, y0);
    let i10 = idx(x1, y0);
    let i01 = idx(x0, y1);
    let i11 = idx(x1, y1);

    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let top = img.rgba[i00 + c] as f32 * (1.0 - tx) + img.rgba[i10 + c] as f32 * tx;
        let bot = img.rgba[i01 + c] as f32 * (1.0 - tx) + img.rgba[i11 + c] as f32 * tx;
        out[c] = top * (1.0 - ty) + bot * ty;
    }
    out
}

fn scale_alpha(c: Rgba8, factor: f32) -> Rgba8 {
    Rgba8::new(
        c.r,
        c.g,
        c.b,
        ((c.a as f32) * factor).round().clamp(0.0, 255.0) as u8,
    )
}

fn blend_premul(buf: &mut [u8], width: u32, x: u32, y: u32, src: Rgba8) {
    let idx = ((y * width + x) * 4) as usize;
    let sa = src.a as f32 / 255.0;
    let inv = 1.0 - sa;

    let sr = (src.r as f32 / 255.0) * sa;
    let sg = (src.g as f32 / 255.0) * sa;
    let sb = (src.b as f32 / 255.0) * sa;

    let dr = buf[idx] as f32 / 255.0;
    let dg = buf[idx + 1] as f32 / 255.0;
    let db = buf[idx + 2] as f32 / 255.0;
    let da = buf[idx + 3] as f32 / 255.0;

    buf[idx] = ((sr + dr * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[idx + 1] = ((sg + dg * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[idx + 2] = ((sb + db * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[idx + 3] = ((sa + da * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
}
