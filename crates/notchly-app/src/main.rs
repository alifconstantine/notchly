//! Notchly — Windows 11 Apple-Minimalist Liquid Glass Dynamic Island (Full Phase 2 Clean-Room Rust).
//!
//! Features:
//! - Zero-copy DX12 DirectComposition (`DxgiFromVisual`) + `al1h3n/liquid-rust` + Smooth-Union Side Bubble
//! - Zero-Idle Hybrid VSync animation loop (`GetMessageW` idle -> `PeekMessageW` + VSync during springs)
//! - Background-thread Windows 11 WGC Live Glass + Wallpaper Glass fallback
//! - Native `< 1 ms` COM WMI laptop brightness + 60 Hz throttled real-time sliders
//! - 8 Lucide icon tabs: Media, System (6-card sparklines), Controls (+ inline Wi-Fi Picker,
//!   Bluetooth Picker, Per-App Audio Mixer & Output Switcher), Focus, Calendar (+ Events & `.ics`),
//!   Quick Notes, Clipboard History, File Shelf
//! - Atomic `%LOCALAPPDATA%\Notchly\config.json`, Single-Instance guard, Multi-Shape (`Capsule`/`Notch`),
//!   Drag-to-Reposition with center snap, Privacy Dots, Lock Keys, Downloads watcher, and Screenshot helper.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::Local;
use notchly_core::{
    AppAudioSession, AudioOutputDevice, BluetoothDevice, CalendarEvent, CalendarState,
    ClipboardSnapshot, ClockSnapshot, CollapsedMode, ControlsSnapshot, ControlsSubView,
    DiagnosticsSnapshot, FocusMode, FocusSnapshot, GlassPreset, InkPalette, Locale, MediaSnapshot,
    NotchConfig, NotchMetrics, NotchPosition, NotchShape, NotchState, NotchTab, QuickNote, RectF,
    Rgba8, SettingsAction, SettingsRequest, SettingsResponse, SettingsSnapshot, ShelfSnapshot,
    SideBubbleKind, SystemSnapshot, ToastKind, WifiNetwork, parse_ics_events,
};
use notchly_platform::{
    LiveBackdropCapture, OverlayCallbacks, OverlayEvent, OverlayWindow, SettingsPipeServer,
    SingleInstanceGuard, TimerSchedule, WM_SETTINGS_IPC, capture_primary_monitor_with_overlay,
    current_process_ram_mb, extract_wallpaper_theme, is_startup_enabled,
    launch_or_focus_settings_window, open_folder_in_explorer, sample_monitor_backdrop,
    set_startup_enabled,
};
use notchly_render::NotchRenderer;
use notchly_render::overlay_2d::{CollapsedUiModel, ExpandedUiModel, HoverItem};
use notchly_services::audio::AudioService;
use notchly_services::bluetooth::BluetoothService;
use notchly_services::clipboard::ClipboardService;
use notchly_services::controls::ControlsService;
use notchly_services::fullscreen::FullscreenDetector;
use notchly_services::media::{MediaCommand, MediaService};
use notchly_services::power::PowerService;
use notchly_services::shelf::ShelfService;
use notchly_services::system::SystemMonitor;
use notchly_services::tray::{TrayAction, TrayIcon, WM_TRAY_ICON};
use notchly_services::watchers::LiveWatchers;
use notchly_services::wifi::WifiService;
use tracing::{error, info, warn};

const WM_RBUTTONUP_MSG: isize = 0x0205;

struct CliOptions {
    locale: Option<Locale>,
    preset: Option<GlassPreset>,
    shape: Option<NotchShape>,
    position: Option<NotchPosition>,
    live_glass: Option<bool>,
    quit_after_secs: Option<f32>,
    dump_frame: Option<PathBuf>,
    start_expanded: bool,
    start_tab: NotchTab,
    start_sub: ControlsSubView,
    demo_bubble: bool,
    settings_ui: bool,
}

fn parse_cli() -> CliOptions {
    let mut locale = None;
    let mut preset = None;
    let mut shape = None;
    let mut position = None;
    let mut live_glass = None;
    let mut quit_after_secs = None;
    let mut dump_frame = None;
    let mut start_expanded = false;
    let mut start_tab = NotchTab::Media;
    let mut start_sub = ControlsSubView::Main;
    let mut demo_bubble = false;
    let mut settings_ui = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lang" => {
                if let Some(val) = args.next() {
                    locale = Some(match val.to_lowercase().as_str() {
                        "id" => Locale::Id,
                        "zh" | "zh-cn" => Locale::ZhCn,
                        "ja" | "jp" => Locale::Ja,
                        _ => Locale::En,
                    });
                }
            }
            "--preset" => {
                if let Some(val) = args.next() {
                    preset = Some(match val.to_lowercase().as_str() {
                        "clear" => GlassPreset::Clear,
                        _ => GlassPreset::Frosted,
                    });
                }
            }
            "--shape" => {
                if let Some(val) = args.next() {
                    shape = Some(match val.to_lowercase().as_str() {
                        "notch" => NotchShape::Notch,
                        _ => NotchShape::Capsule,
                    });
                }
            }
            "--pos" => {
                if let Some(val) = args.next() {
                    position = Some(NotchPosition::from_str_lossy(&val));
                }
            }
            "--no-live-glass" => {
                live_glass = Some(false);
            }
            "--quit-after" => {
                if let Some(val) = args.next() {
                    quit_after_secs = val.parse::<f32>().ok();
                }
            }
            "--dump-frame" => {
                if let Some(val) = args.next() {
                    dump_frame = Some(PathBuf::from(val));
                }
            }
            "--expanded" => {
                start_expanded = true;
            }
            "--demo-bubble" => {
                demo_bubble = true;
            }
            "--settings-ui" => {
                settings_ui = true;
            }
            "--tab" => {
                if let Some(val) = args.next() {
                    start_tab = match val.to_lowercase().as_str() {
                        "system" => NotchTab::System,
                        "controls" => NotchTab::Controls,
                        "focus" => NotchTab::Focus,
                        "calendar" => NotchTab::Calendar,
                        "notes" => NotchTab::Notes,
                        "clipboard" => NotchTab::Clipboard,
                        "shelf" => NotchTab::Shelf,
                        _ => NotchTab::Media,
                    };
                }
            }
            "--sub" => {
                if let Some(val) = args.next() {
                    start_sub = match val.to_lowercase().as_str() {
                        "wifi" => ControlsSubView::Wifi,
                        "bluetooth" | "bt" => ControlsSubView::Bluetooth,
                        "mixer" => ControlsSubView::AudioMixer,
                        _ => ControlsSubView::Main,
                    };
                }
            }
            _ => {}
        }
    }

    CliOptions {
        locale,
        preset,
        shape,
        position,
        live_glass,
        quit_after_secs,
        dump_frame,
        start_expanded,
        start_tab,
        start_sub,
        demo_bubble,
        settings_ui,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DragTarget {
    None,
    VolumeSliderControls,
    VolumeSliderMedia,
    BrightnessSlider,
    MediaScrubber,
    AppMixerSlider(usize),
}

struct NotchApp {
    config: NotchConfig,
    metrics: NotchMetrics,
    renderer: NotchRenderer,
    state: NotchState,
    shape: NotchShape,
    position: NotchPosition,
    active_tab: NotchTab,
    controls_sub: ControlsSubView,
    pinned: bool,
    animating: bool,
    locale: Locale,
    ink: InkPalette,
    wallpaper_palette: Vec<[u8; 3]>,
    wallpaper_preview_data_url: Option<String>,
    auto_hide_peeking: bool,
    auto_hide_leave_at: Option<Instant>,
    clock: ClockSnapshot,
    calendar: CalendarState,
    media_svc: MediaService,
    media_gen: u64,
    media: MediaSnapshot,
    audio_svc: AudioService,
    controls_svc: ControlsService,
    controls: ControlsSnapshot,
    wifi_svc: WifiService,
    wifi_networks: Vec<WifiNetwork>,
    bt_svc: BluetoothService,
    bt_devices: Vec<BluetoothDevice>,
    audio_outputs: Vec<AudioOutputDevice>,
    app_sessions: Vec<AppAudioSession>,
    watchers: LiveWatchers,
    last_privacy_label: Option<String>,
    power_svc: PowerService,
    system_mon: SystemMonitor,
    system: SystemSnapshot,
    focus: FocusSnapshot,
    last_focus_tick: Instant,
    clipboard_svc: ClipboardService,
    clipboard: ClipboardSnapshot,
    shelf_svc: ShelfService,
    shelf: ShelfSnapshot,
    fullscreen: FullscreenDetector,
    hidden_by_fullscreen: bool,
    tray: Option<TrayIcon>,
    ipc_server: Option<SettingsPipeServer>,
    live_capture: Option<LiveBackdropCapture>,
    last_backdrop_lum: f32,
    toast: Option<(ToastKind, Instant)>,
    side_bubble: Option<(SideBubbleKind, Instant)>,
    hovered: bool,
    hover_item: HoverItem,
    drag_target: DragTarget,
    last_drag_apply: Instant,
    brightness_grace_until: Instant,
    pointer_down_inside: bool,
    eq_phase: u32,
    last_eq_tick: Instant,
    quit: bool,
    last_step: Instant,
    started_at: Instant,
    quit_after: Option<Duration>,
    dump_frame: Option<PathBuf>,
    last_collapsed_mode: CollapsedMode,
}

impl NotchApp {
    fn new(
        window: &OverlayWindow,
        mut config: NotchConfig,
        cli: CliOptions,
    ) -> Result<Self, String> {
        let locale = cli.locale.unwrap_or_else(|| config.parsed_locale());
        let preset = cli.preset.unwrap_or_else(|| config.parsed_preset());
        let shape = cli.shape.unwrap_or_else(|| config.parsed_shape());
        let position = cli.position.unwrap_or_else(|| config.parsed_position());
        let want_live_glass = cli.live_glass.unwrap_or(config.live_glass);

        window.set_anchor_position(position);

        let metrics = NotchMetrics::default();
        let (win_x, win_y) = window.offset_in_monitor();
        let (phys_w, phys_h) = window.physical_size();
        let backdrop = sample_monitor_backdrop(window.monitor(), win_x, win_y, phys_w, phys_h);
        let wp_theme = extract_wallpaper_theme(window.monitor());
        let wallpaper_palette = wp_theme.palette;
        let wallpaper_preview_data_url = wp_theme.preview_data_url;
        if config.accent_from_wallpaper
            && let Some(&first_col) = wallpaper_palette.first()
        {
            config.accent_rgb = first_col;
        }
        let last_backdrop_lum = backdrop.pill_luminance;
        let ink = resolve_ink_for_mode(&config.theme_mode, last_backdrop_lum);

        let initial_state = if cli.start_expanded {
            NotchState::Expanded
        } else {
            NotchState::Collapsed
        };
        let initial_pill = metrics.target_rect_positioned(
            NotchState::Collapsed,
            CollapsedMode::Clock,
            false,
            shape,
            position,
            config.pill_width_scale,
        );
        let mut renderer =
            NotchRenderer::new(window, &backdrop, initial_pill, preset, ink.dark_backdrop)?;
        renderer.set_shape(shape);
        renderer.set_position(position, initial_pill);
        renderer.set_glass_material(config.glass);
        if cli.start_expanded {
            let exp_rect = metrics.target_rect_positioned(
                NotchState::Expanded,
                CollapsedMode::Clock,
                false,
                shape,
                position,
                config.pill_width_scale,
            );
            renderer.set_pill_target(exp_rect, true, metrics.expanded_radius);
        }

        let mut live_glass_active = false;
        let mut live_capture = None;
        if want_live_glass {
            window.set_exclude_from_capture(true);
            match LiveBackdropCapture::start(window.monitor(), win_x, win_y, phys_w, phys_h) {
                Ok(cap) => {
                    live_capture = Some(cap);
                    live_glass_active = true;
                    info!("Windows 11 async WGC Live Glass enabled");
                }
                Err(e) => {
                    window.set_exclude_from_capture(false);
                    warn!(error = %e, "WGC Live Glass unavailable; using wallpaper backdrop");
                }
            }
        }

        let media_svc = MediaService::start();
        let (media_gen, media) = media_svc.snapshot();
        let audio_svc = AudioService::new();
        let (vol, muted) = audio_svc.master_volume();
        let mic_muted = audio_svc.mic_muted();
        let controls_svc = ControlsService::new();
        let controls = ControlsSnapshot {
            volume: vol,
            muted,
            brightness: controls_svc.brightness(),
            wifi_on: controls_svc.wifi_on(),
            bluetooth_on: controls_svc.bluetooth_on(),
            dark_mode: controls_svc.dark_mode(),
            keep_awake: controls_svc.keep_awake(),
            mic_muted,
            live_glass: live_glass_active,
            preset,
        };

        let wifi_svc = WifiService::new();
        let bt_svc = BluetoothService::new();
        let wifi_networks = wifi_svc.list_networks();
        let bt_devices = if cli.start_sub == ControlsSubView::Bluetooth {
            bt_svc.list_devices()
        } else {
            Vec::new()
        };
        let (audio_outputs, app_sessions) = if cli.start_sub == ControlsSubView::AudioMixer {
            (
                audio_svc.list_output_devices(),
                audio_svc.list_app_sessions(),
            )
        } else {
            (Vec::new(), Vec::new())
        };

        let mut power_svc = PowerService::new();
        let battery = power_svc.sample();
        let mut system_mon = SystemMonitor::new();
        let system = system_mon.sample(battery);

        let clipboard_svc = ClipboardService::new();
        let clipboard = clipboard_svc.snapshot();
        let shelf_svc = ShelfService::new();
        let shelf = shelf_svc.snapshot();
        let watchers = LiveWatchers::new();

        let fullscreen = FullscreenDetector::new(window.hwnd_raw());
        let tray = match TrayIcon::new(window.hwnd_raw(), WM_TRAY_ICON) {
            Ok(t) => Some(t),
            Err(e) => {
                warn!(error = %e, "Failed to register system tray icon");
                None
            }
        };

        let ipc_server = if cli.dump_frame.is_none() && cli.quit_after_secs.is_none() {
            Some(SettingsPipeServer::start(
                window.hwnd_raw(),
                WM_SETTINGS_IPC,
            ))
        } else {
            None
        };

        let now = Instant::now();
        let local_now = Local::now();
        let use_24h = config.use_24h_clock;
        let mut app = Self {
            config,
            metrics,
            renderer,
            state: initial_state,
            shape,
            position,
            active_tab: cli.start_tab,
            controls_sub: cli.start_sub,
            pinned: false,
            animating: cli.start_expanded || cli.demo_bubble,
            locale,
            ink,
            wallpaper_palette,
            wallpaper_preview_data_url,
            auto_hide_peeking: false,
            auto_hide_leave_at: None,
            clock: ClockSnapshot::from_datetime_fmt(local_now, locale, use_24h),
            calendar: CalendarState::from_date(local_now.date_naive()),
            media_svc,
            media_gen,
            media,
            audio_svc,
            controls_svc,
            controls,
            wifi_svc,
            wifi_networks,
            bt_svc,
            bt_devices,
            audio_outputs,
            app_sessions,
            watchers,
            last_privacy_label: None,
            power_svc,
            system_mon,
            system,
            focus: FocusSnapshot::default(),
            last_focus_tick: now,
            clipboard_svc,
            clipboard,
            shelf_svc,
            shelf,
            fullscreen,
            hidden_by_fullscreen: false,
            tray,
            ipc_server,
            live_capture,
            last_backdrop_lum,
            toast: None,
            side_bubble: None,
            hovered: false,
            hover_item: HoverItem::None,
            drag_target: DragTarget::None,
            last_drag_apply: now,
            brightness_grace_until: now,
            pointer_down_inside: false,
            eq_phase: 0,
            last_eq_tick: now,
            quit: false,
            last_step: now,
            started_at: now,
            quit_after: cli.quit_after_secs.map(Duration::from_secs_f32),
            dump_frame: cli.dump_frame,
            last_collapsed_mode: CollapsedMode::Clock,
        };

        if cli.demo_bubble && !cli.start_expanded {
            app.show_side_bubble(SideBubbleKind::CapsLock(true), 5000);
        }

        // Pre-warm both cached UI textures so the very first open/close click uses 0.0 ms CPU text shaping!
        let col_model = app.build_collapsed_model();
        let exp_model = app.build_expanded_model();
        app.renderer
            .sync_ui_caches(Some(&col_model), Some(&exp_model), &app.metrics);
        if (!app.config.island_enabled || app.config.auto_hide)
            && app.dump_frame.is_none()
            && !cli.start_expanded
        {
            window.set_visible(false);
        }

        Ok(app)
    }

    fn drain_controls_updates(&mut self) -> bool {
        if self.controls_svc.poll_updates() {
            // Never snap the brightness slider backward during/right after active user drag!
            if self.drag_target != DragTarget::BrightnessSlider
                && Instant::now() >= self.brightness_grace_until
            {
                self.controls.brightness = self.controls_svc.brightness();
            }
            self.controls.wifi_on = self.controls_svc.wifi_on();
            self.controls.bluetooth_on = self.controls_svc.bluetooth_on();
            self.controls.dark_mode = self.controls_svc.dark_mode();
            true
        } else {
            false
        }
    }

    fn save_config(&mut self) {
        self.config.live_glass = self.controls.live_glass;
        self.config.set_preset(self.controls.preset);
        self.config.set_shape(self.shape);
        self.config.set_position(self.position);
        if let Err(e) = self.config.save_default() {
            warn!(error = %e, "Failed to save Notchly config");
        }
    }

    fn sync_effective_visibility(&mut self, window: &OverlayWindow) {
        let keep_shown = self.state.is_expanded()
            || self.hovered
            || self.auto_hide_peeking
            || self.side_bubble.is_some()
            || self.toast.is_some();
        let should_show = self.config.island_enabled
            && !self.hidden_by_fullscreen
            && (!self.config.auto_hide || keep_shown);
        if window.is_visible() != should_show {
            window.set_visible(should_show);
            if let Some(cap) = &self.live_capture {
                cap.set_paused(!should_show);
            }
        }
    }

    fn current_collapsed_mode(&self) -> CollapsedMode {
        if self.toast.is_some() {
            CollapsedMode::Toast
        } else if self.config.show_timer && self.focus.running {
            CollapsedMode::Focus
        } else if self.config.show_media && self.media.active && self.media.playing {
            CollapsedMode::Media
        } else {
            CollapsedMode::Clock
        }
    }

    fn side_bubble_width(kind: &SideBubbleKind) -> f32 {
        match kind {
            SideBubbleKind::Copied => 82.0,
            SideBubbleKind::CapsLock(_) | SideBubbleKind::NumLock(_) => 94.0,
            SideBubbleKind::PrivacyMic(_) | SideBubbleKind::PrivacyCam(_) => 108.0,
            _ => 126.0,
        }
    }

    fn show_side_bubble(&mut self, kind: SideBubbleKind, duration_ms: u64) {
        if self.state.is_expanded() {
            return;
        }
        let pill = self.metrics.target_rect_positioned(
            NotchState::Collapsed,
            self.current_collapsed_mode(),
            self.hovered,
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );
        let target = self.metrics.side_bubble_rect_positioned(
            pill,
            Self::side_bubble_width(&kind),
            self.position,
        );
        self.side_bubble = Some((kind, Instant::now() + Duration::from_millis(duration_ms)));
        self.renderer.set_side_bubble(Some(target), pill);
        self.animating = true;
        self.last_step = Instant::now();
    }

    fn dismiss_side_bubble(&mut self) {
        if self.side_bubble.take().is_some() {
            let pill = self.renderer.current_pill_rect();
            self.renderer.set_side_bubble(None, pill);
            self.animating = true;
            self.last_step = Instant::now();
        }
    }

    fn accent_rgba(&self) -> Rgba8 {
        let [r, g, b] = self.config.accent_rgb;
        Rgba8::new(r, g, b, 240)
    }

    fn build_collapsed_model(&self) -> CollapsedUiModel {
        let mode = self.current_collapsed_mode();
        let target_pill = self.metrics.target_rect_positioned(
            NotchState::Collapsed,
            mode,
            false,
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );
        let side_bubble = self.side_bubble.as_ref().map(|(kind, _)| {
            let b_rect = self.metrics.side_bubble_rect_positioned(
                target_pill,
                Self::side_bubble_width(kind),
                self.position,
            );
            (b_rect, kind.clone())
        });
        CollapsedUiModel {
            target_pill,
            mode,
            clock: self.clock.clone(),
            media: self.media.clone(),
            focus: self.focus,
            toast: self.toast.as_ref().map(|(k, _)| k.clone()),
            side_bubble,
            locale: self.locale,
            ink: self.ink,
            accent: self.accent_rgba(),
            show_time: self.config.show_time,
            show_date: self.config.show_date,
            eq_phase: self.eq_phase,
        }
    }

    fn build_expanded_model(&self) -> ExpandedUiModel {
        ExpandedUiModel {
            target_panel: self.metrics.target_rect_positioned(
                NotchState::Expanded,
                CollapsedMode::Clock,
                false,
                self.shape,
                self.position,
                self.config.pill_width_scale,
            ),
            active_tab: self.active_tab,
            controls_sub: self.controls_sub,
            shape: self.shape,
            pinned: self.pinned,
            clock: self.clock.clone(),
            media: self.media.clone(),
            controls: self.controls.clone(),
            wifi_networks: self.wifi_networks.clone(),
            bt_devices: self.bt_devices.clone(),
            audio_outputs: self.audio_outputs.clone(),
            app_sessions: self.app_sessions.clone(),
            system: self.system,
            focus: self.focus,
            calendar: self.calendar,
            calendar_events: self.config.calendar_events.clone(),
            notes: self.config.notes.clone(),
            clipboard: self.clipboard.clone(),
            shelf: self.shelf.clone(),
            locale: self.locale,
            ink: self.ink,
            accent: self.accent_rgba(),
            enabled_tabs: self.config.enabled_tabs,
            hover: self.hover_item,
            eq_phase: self.eq_phase,
        }
    }

    fn expand_progress(&self, cur_pill: RectF) -> f32 {
        let base_h = self.metrics.collapsed_clock_height;
        let denom = (self.metrics.expanded_height - base_h).max(1.0);
        ((cur_pill.height - base_h) / denom).clamp(0.0, 1.0)
    }

    fn desired_schedule(&self, animating: bool) -> TimerSchedule {
        let now = Local::now();
        let mut next_clock_ms = if (self.state.is_expanded()
            && (self.active_tab == NotchTab::Calendar
                || (self.active_tab == NotchTab::Media
                    && self.media.playing
                    && self.media.has_timeline)))
            || self.focus.running
        {
            ClockSnapshot::ms_until_next_second(now)
        } else {
            ClockSnapshot::ms_until_next_minute(now)
        };
        if let Some((_, expires)) = &self.toast {
            let rem = expires.saturating_duration_since(Instant::now());
            next_clock_ms = next_clock_ms.min(rem.as_millis().max(40) as u32);
        }
        if let Some((_, expires)) = &self.side_bubble {
            let rem = expires.saturating_duration_since(Instant::now());
            next_clock_ms = next_clock_ms.min(rem.as_millis().max(40) as u32);
        }
        if let Some(limit) = self.quit_after {
            let rem = limit.saturating_sub(self.started_at.elapsed());
            next_clock_ms = next_clock_ms.min(rem.as_millis().max(40) as u32);
        }

        let live_ms = if self.hidden_by_fullscreen {
            None
        } else if self.live_capture.is_some() {
            Some(33)
        } else if self.media.active && self.media.playing {
            Some(66)
        } else {
            Some(120) // Lightweight Lock-Key watcher tick (~8 Hz)
        };

        TimerSchedule {
            animating,
            live_ms,
            next_clock_ms,
        }
    }

    fn show_toast(&mut self, kind: ToastKind, duration_ms: u64) {
        self.toast = Some((kind, Instant::now() + Duration::from_millis(duration_ms)));
        self.sync_collapsed_size_if_needed();
    }

    fn sync_collapsed_size_if_needed(&mut self) -> bool {
        let mode = self.current_collapsed_mode();
        if !self.state.is_expanded() && mode != self.last_collapsed_mode {
            self.last_collapsed_mode = mode;
            let target = self.metrics.target_rect_positioned(
                NotchState::Collapsed,
                mode,
                self.hovered,
                self.shape,
                self.position,
                self.config.pill_width_scale,
            );
            self.renderer.set_collapsed_target(target);
            self.animating = true;
            self.last_step = Instant::now();
            return true;
        }
        false
    }

    fn toggle_expand(&mut self) {
        self.state = self.state.toggle();
        let expanded = self.state.is_expanded();
        let local_now = Local::now();
        self.clock =
            ClockSnapshot::from_datetime_fmt(local_now, self.locale, self.config.use_24h_clock);
        self.calendar.sync_today(local_now.date_naive());
        self.hover_item = HoverItem::None;
        self.drag_target = DragTarget::None;

        if expanded {
            self.dismiss_side_bubble();
            if self.media.active && self.media.playing && self.config.enabled_tabs[0] {
                self.active_tab = NotchTab::Media;
            } else if self.focus.running && self.config.enabled_tabs[3] {
                self.active_tab = NotchTab::Focus;
            }
            if !self.config.enabled_tabs[self.active_tab.index()]
                && let Some((idx, _)) = self
                    .config
                    .enabled_tabs
                    .iter()
                    .enumerate()
                    .find(|(_, on)| **on)
            {
                self.active_tab = NotchTab::ALL[idx];
            }
            if self.active_tab == NotchTab::System {
                let bat = self.power_svc.sample();
                self.system = self.system_mon.sample(bat);
            }
        } else {
            self.controls_sub = ControlsSubView::Main;
        }

        let mode = self.current_collapsed_mode();
        self.last_collapsed_mode = mode;
        let target = self.metrics.target_rect_positioned(
            self.state,
            mode,
            self.hovered && !expanded,
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );
        self.renderer
            .set_pill_target(target, expanded, self.metrics.expanded_radius);
        self.animating = true;
        self.last_step = Instant::now();
    }

    fn toggle_shape(&mut self) {
        self.shape = self.shape.toggle();
        self.renderer.set_shape(self.shape);
        let mode = self.current_collapsed_mode();
        let target = self.metrics.target_rect_positioned(
            self.state,
            mode,
            self.hovered && !self.state.is_expanded(),
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );
        self.renderer.set_pill_target(
            target,
            self.state.is_expanded(),
            self.metrics.expanded_radius,
        );
        self.animating = true;
        self.last_step = Instant::now();
        self.save_config();
    }

    fn toggle_live_glass(&mut self, window: &OverlayWindow) {
        if self.controls.live_glass {
            if let Some(mut cap) = self.live_capture.take() {
                cap.stop();
            }
            window.set_exclude_from_capture(false);
            self.controls.live_glass = false;
            self.reload_wallpaper(window);
            info!("Live Glass disabled; switched to wallpaper backdrop");
        } else {
            let (win_x, win_y) = window.offset_in_monitor();
            let (phys_w, phys_h) = window.physical_size();
            window.set_exclude_from_capture(true);
            match LiveBackdropCapture::start(window.monitor(), win_x, win_y, phys_w, phys_h) {
                Ok(cap) => {
                    self.live_capture = Some(cap);
                    self.controls.live_glass = true;
                    info!("Live Glass enabled");
                }
                Err(e) => {
                    window.set_exclude_from_capture(false);
                    warn!(error = %e, "Failed to start WGC Live Glass");
                }
            }
        }
        self.save_config();
    }

    fn toggle_preset(&mut self) {
        self.controls.preset = self.controls.preset.toggle();
        self.renderer.set_preset(self.controls.preset);
        self.animating = true;
        self.last_step = Instant::now();
        self.save_config();
    }

    fn reload_wallpaper(&mut self, window: &OverlayWindow) {
        let (win_x, win_y) = window.offset_in_monitor();
        let (phys_w, phys_h) = window.physical_size();
        let backdrop = sample_monitor_backdrop(window.monitor(), win_x, win_y, phys_w, phys_h);
        self.last_backdrop_lum = backdrop.pill_luminance;
        self.ink = resolve_ink_for_mode(&self.config.theme_mode, self.last_backdrop_lum);
        self.renderer.update_backdrop_rgba(
            backdrop.width,
            backdrop.height,
            &backdrop.rgba,
            self.ink.dark_backdrop,
        );
    }

    fn restart_backdrop_after_move(&mut self, window: &OverlayWindow) {
        if self.controls.live_glass {
            if let Some(mut cap) = self.live_capture.take() {
                cap.stop();
            }
            let (win_x, win_y) = window.offset_in_monitor();
            let (phys_w, phys_h) = window.physical_size();
            if let Ok(cap) =
                LiveBackdropCapture::start(window.monitor(), win_x, win_y, phys_w, phys_h)
            {
                self.live_capture = Some(cap);
            }
        } else {
            self.reload_wallpaper(window);
        }
    }

    fn open_controls_sub(&mut self, sub: ControlsSubView) {
        self.controls_sub = sub;
        self.hover_item = HoverItem::None;
        match sub {
            ControlsSubView::Wifi => {
                self.wifi_svc.trigger_scan();
                self.wifi_networks = self.wifi_svc.list_networks();
            }
            ControlsSubView::Bluetooth => {
                self.bt_devices = self.bt_svc.list_devices();
            }
            ControlsSubView::AudioMixer => {
                self.audio_outputs = self.audio_svc.list_output_devices();
                self.app_sessions = self.audio_svc.list_app_sessions();
            }
            ControlsSubView::Main => {}
        }
    }

    fn compute_hover(&self, x: f32, y: f32) -> HoverItem {
        if !self.state.is_expanded() {
            return HoverItem::None;
        }
        let panel = self.metrics.target_rect_positioned(
            NotchState::Expanded,
            CollapsedMode::Clock,
            false,
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );
        let tb = self.metrics.tab_bar(panel);
        for (i, rect) in tb.tabs.iter().enumerate() {
            if rect.contains(x, y) && self.config.enabled_tabs[i] {
                return HoverItem::Tab(i);
            }
        }
        if tb.settings_btn.contains(x, y) {
            return HoverItem::SettingsBtn;
        }
        if tb.pin_btn.contains(x, y) {
            return HoverItem::PinBtn;
        }
        if tb.glass_btn.contains(x, y) {
            return HoverItem::GlassBtn;
        }
        if tb.collapse_btn.contains(x, y) {
            return HoverItem::CollapseBtn;
        }

        match self.active_tab {
            NotchTab::Media => {
                let ml = self.metrics.media_layout(panel);
                if ml.back_10_btn.contains(x, y) {
                    HoverItem::MediaBack10
                } else if ml.prev_btn.contains(x, y) {
                    HoverItem::MediaPrev
                } else if ml.play_btn.contains(x, y) {
                    HoverItem::MediaPlay
                } else if ml.next_btn.contains(x, y) {
                    HoverItem::MediaNext
                } else if ml.fwd_10_btn.contains(x, y) {
                    HoverItem::MediaFwd10
                } else {
                    HoverItem::None
                }
            }
            NotchTab::System => HoverItem::None,
            NotchTab::Controls => match self.controls_sub {
                ControlsSubView::Main => {
                    let cl = self.metrics.controls_layout(panel);
                    if cl.mixer_btn.contains(x, y) {
                        return HoverItem::ControlMixerBtn;
                    }
                    if cl.wifi_picker_btn.contains(x, y) {
                        return HoverItem::ControlWifiPicker;
                    }
                    if cl.bt_picker_btn.contains(x, y) {
                        return HoverItem::ControlBtPicker;
                    }
                    for (i, rect) in cl.tiles.iter().enumerate() {
                        if rect.contains(x, y) {
                            return HoverItem::ControlTile(i);
                        }
                    }
                    HoverItem::None
                }
                sub_kind => {
                    let has_chips = sub_kind == ControlsSubView::AudioMixer;
                    let sub = self.metrics.sub_list_layout(panel, has_chips);
                    if sub.back_btn.contains(x, y) {
                        return HoverItem::SubBackBtn;
                    }
                    if sub.action_btn.contains(x, y) {
                        return HoverItem::SubActionBtn;
                    }
                    if has_chips {
                        for (i, chip) in sub
                            .output_chips
                            .iter()
                            .take(self.audio_outputs.len())
                            .enumerate()
                        {
                            if chip.contains(x, y) {
                                return HoverItem::SubOutputChip(i);
                            }
                        }
                    }
                    let count = match sub_kind {
                        ControlsSubView::Wifi => self.wifi_networks.len().min(5),
                        ControlsSubView::Bluetooth => self.bt_devices.len().min(5),
                        ControlsSubView::AudioMixer => self.app_sessions.len().min(4),
                        ControlsSubView::Main => 0,
                    };
                    for (i, row) in sub.rows.iter().enumerate().take(count) {
                        if row.contains(x, y) {
                            return HoverItem::SubRow(i);
                        }
                    }
                    HoverItem::None
                }
            },
            NotchTab::Focus => {
                let fl = self.metrics.focus_layout(panel);
                for (i, rect) in fl.mode_tabs.iter().enumerate() {
                    if rect.contains(x, y) {
                        return HoverItem::FocusModeTab(i);
                    }
                }
                if fl.start_pause_btn.contains(x, y) {
                    HoverItem::FocusStart
                } else if fl.reset_btn.contains(x, y) {
                    HoverItem::FocusReset
                } else if self.focus.mode != FocusMode::Stopwatch && fl.minus_btn.contains(x, y) {
                    HoverItem::FocusMinus
                } else if self.focus.mode != FocusMode::Stopwatch && fl.plus_btn.contains(x, y) {
                    HoverItem::FocusPlus
                } else {
                    HoverItem::None
                }
            }
            NotchTab::Calendar => {
                let cal = self.metrics.calendar_layout(panel);
                if cal.prev_month_btn.contains(x, y) {
                    return HoverItem::CalPrev;
                }
                if cal.next_month_btn.contains(x, y) {
                    return HoverItem::CalNext;
                }
                if cal.add_event_btn.contains(x, y) {
                    return HoverItem::CalAddEvent;
                }
                for (i, rect) in cal.day_cells.iter().enumerate() {
                    if rect.contains(x, y) {
                        return HoverItem::CalDay(i);
                    }
                }
                HoverItem::None
            }
            NotchTab::Notes => {
                let nl = self.metrics.notes_layout(panel);
                if nl.add_from_clip_btn.contains(x, y) {
                    return HoverItem::NoteAddClip;
                }
                if nl.clear_done_btn.contains(x, y) {
                    return HoverItem::NoteClearDone;
                }
                let count = self.config.notes.len().min(5);
                for i in 0..count {
                    if nl.delete_btns[i].contains(x, y) {
                        return HoverItem::NoteDelete(i);
                    }
                    if nl.rows[i].contains(x, y) {
                        return HoverItem::NoteRow(i);
                    }
                }
                HoverItem::None
            }
            NotchTab::Clipboard => {
                let cl = self.metrics.clipboard_layout(panel);
                if cl.clear_btn.contains(x, y) {
                    return HoverItem::ClipClear;
                }
                for (i, rect) in cl.rows.iter().take(self.clipboard.items.len()).enumerate() {
                    if rect.contains(x, y) {
                        return HoverItem::ClipRow(i);
                    }
                }
                HoverItem::None
            }
            NotchTab::Shelf => {
                let sl = self.metrics.shelf_layout(panel);
                if sl.clear_btn.contains(x, y) {
                    return HoverItem::ShelfClear;
                }
                let count = self.shelf.items.len().min(4);
                for i in 0..count {
                    if sl.remove_btns[i].contains(x, y) {
                        return HoverItem::ShelfRemove(i);
                    }
                    if sl.rows[i].contains(x, y) {
                        return HoverItem::ShelfRow(i);
                    }
                }
                HoverItem::None
            }
        }
    }

    fn apply_drag(&mut self, x: f32, force: bool) -> bool {
        // Throttle rapid mouse-move slider drags cleanly to ~60 Hz so cosmic-text never queues up lag!
        if !force && self.last_drag_apply.elapsed() < Duration::from_millis(16) {
            return false;
        }
        self.last_drag_apply = Instant::now();

        let panel = self.metrics.target_rect_positioned(
            NotchState::Expanded,
            CollapsedMode::Clock,
            false,
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );
        match self.drag_target {
            DragTarget::VolumeSliderControls => {
                let cl = self.metrics.controls_layout(panel);
                let frac = cl.volume_slider.fraction_x(x);
                self.audio_svc.set_master_volume(frac);
                self.controls.volume = frac;
                self.controls.muted = false;
                true
            }
            DragTarget::VolumeSliderMedia => {
                let ml = self.metrics.media_layout(panel);
                let frac = ml.vol_slider.fraction_x(x);
                self.audio_svc.set_master_volume(frac);
                self.controls.volume = frac;
                self.controls.muted = false;
                true
            }
            DragTarget::BrightnessSlider => {
                let cl = self.metrics.controls_layout(panel);
                let frac = cl.brightness_slider.fraction_x(x);
                self.controls_svc.set_brightness(frac);
                self.controls.brightness = Some(frac);
                self.brightness_grace_until = Instant::now() + Duration::from_millis(450);
                true
            }
            DragTarget::MediaScrubber => {
                let ml = self.metrics.media_layout(panel);
                let frac = ml.scrubber.fraction_x(x);
                if self.media.active && self.media.has_timeline && self.media.duration_secs > 0.5 {
                    self.media_svc.send(MediaCommand::SeekFraction(frac));
                    self.media.position_secs = frac as f64 * self.media.duration_secs;
                    return true;
                }
                false
            }
            DragTarget::AppMixerSlider(idx) => {
                let sub = self.metrics.sub_list_layout(panel, true);
                if let Some(sess) = self.app_sessions.get_mut(idx) {
                    let frac = sub.row_sliders[idx].fraction_x(x);
                    let pid = sess.pid;
                    sess.volume = frac;
                    sess.muted = false;
                    self.audio_svc.set_app_volume(pid, frac);
                    return true;
                }
                false
            }
            DragTarget::None => false,
        }
    }

    fn handle_expanded_click(&mut self, x: f32, y: f32, window: &OverlayWindow) -> bool {
        let panel = self.metrics.target_rect_positioned(
            NotchState::Expanded,
            CollapsedMode::Clock,
            false,
            self.shape,
            self.position,
            self.config.pill_width_scale,
        );

        // 1. Top Bar: 8 Icon Tabs + Pin / Glass / Collapse
        let tb = self.metrics.tab_bar(panel);
        for (i, rect) in tb.tabs.iter().enumerate() {
            if rect.contains(x, y) && self.config.enabled_tabs[i] {
                let next_tab = NotchTab::ALL[i];
                if self.active_tab != next_tab || self.controls_sub != ControlsSubView::Main {
                    self.active_tab = next_tab;
                    self.controls_sub = ControlsSubView::Main;
                    match next_tab {
                        NotchTab::System => {
                            let bat = self.power_svc.sample();
                            self.system = self.system_mon.sample(bat);
                        }
                        NotchTab::Controls => {
                            let (v, m) = self.audio_svc.master_volume();
                            self.controls.volume = v;
                            self.controls.muted = m;
                            self.controls.mic_muted = self.audio_svc.mic_muted();
                            self.controls.dark_mode = self.controls_svc.dark_mode();
                            self.controls.brightness = self.controls_svc.brightness();
                        }
                        NotchTab::Clipboard => {
                            let _ = self.clipboard_svc.poll();
                            self.clipboard = self.clipboard_svc.snapshot();
                        }
                        _ => {}
                    }
                    return true;
                }
                return false;
            }
        }
        if tb.settings_btn.contains(x, y) {
            if let Err(e) = launch_or_focus_settings_window() {
                warn!(error = %e, "Failed to open Settings window");
            }
            return false;
        }
        if tb.pin_btn.contains(x, y) {
            self.pinned = !self.pinned;
            return true;
        }
        if tb.glass_btn.contains(x, y) {
            self.toggle_preset();
            return true;
        }
        if tb.collapse_btn.contains(x, y) {
            self.pinned = false;
            self.toggle_expand();
            return true;
        }

        // 2. Active Tab Content Clicks
        match self.active_tab {
            NotchTab::Media => {
                let ml = self.metrics.media_layout(panel);
                if ml.back_10_btn.contains(x, y) {
                    self.media_svc.send(MediaCommand::SeekDeltaSecs(-10.0));
                    if self.media.has_timeline {
                        self.media.position_secs = (self.media.position_secs - 10.0).max(0.0);
                    }
                    return true;
                }
                if ml.prev_btn.contains(x, y) {
                    self.media_svc.send(MediaCommand::Prev);
                    return true;
                }
                if ml.play_btn.contains(x, y) {
                    self.media_svc.send(MediaCommand::TogglePlayPause);
                    return true;
                }
                if ml.next_btn.contains(x, y) {
                    self.media_svc.send(MediaCommand::Next);
                    return true;
                }
                if ml.fwd_10_btn.contains(x, y) {
                    self.media_svc.send(MediaCommand::SeekDeltaSecs(10.0));
                    if self.media.has_timeline {
                        self.media.position_secs = (self.media.position_secs + 10.0)
                            .min(self.media.duration_secs.max(self.media.position_secs));
                    }
                    return true;
                }
                if ml.vol_mute_btn.contains(x, y) {
                    let (v, m) = self.audio_svc.toggle_master_mute();
                    self.controls.volume = v;
                    self.controls.muted = m;
                    return true;
                }
                if ml.scrubber.contains(x, y) && self.media.has_timeline {
                    let frac = ml.scrubber.fraction_x(x);
                    self.media_svc.send(MediaCommand::SeekFraction(frac));
                    return true;
                }
                false
            }
            NotchTab::System => false,
            NotchTab::Controls => match self.controls_sub {
                ControlsSubView::Main => {
                    let cl = self.metrics.controls_layout(panel);
                    if cl.volume_mute_btn.contains(x, y) {
                        let (v, m) = self.audio_svc.toggle_master_mute();
                        self.controls.volume = v;
                        self.controls.muted = m;
                        return true;
                    }
                    if cl.mixer_btn.contains(x, y) {
                        self.open_controls_sub(ControlsSubView::AudioMixer);
                        return true;
                    }
                    if cl.wifi_picker_btn.contains(x, y) {
                        self.open_controls_sub(ControlsSubView::Wifi);
                        return true;
                    }
                    if cl.bt_picker_btn.contains(x, y) {
                        self.open_controls_sub(ControlsSubView::Bluetooth);
                        return true;
                    }
                    for (i, rect) in cl.tiles.iter().enumerate() {
                        if rect.contains(x, y) {
                            match i {
                                0 => {
                                    self.controls_svc.toggle_wifi();
                                    self.controls.wifi_on = self.controls_svc.wifi_on();
                                }
                                1 => {
                                    self.controls_svc.toggle_bluetooth();
                                    self.controls.bluetooth_on = self.controls_svc.bluetooth_on();
                                }
                                2 => {
                                    self.controls.dark_mode = self.controls_svc.toggle_dark_mode();
                                }
                                3 => {
                                    self.controls.keep_awake =
                                        self.controls_svc.toggle_keep_awake();
                                }
                                4 => {
                                    self.controls.mic_muted = self.audio_svc.toggle_mic_mute();
                                }
                                5 => {
                                    self.active_tab = NotchTab::Focus;
                                }
                                6 => {
                                    self.toggle_live_glass(window);
                                }
                                7 => {
                                    self.toggle_preset();
                                }
                                _ => {}
                            }
                            return true;
                        }
                    }
                    false
                }
                ControlsSubView::Wifi => {
                    let sub = self.metrics.sub_list_layout(panel, false);
                    if sub.back_btn.contains(x, y) {
                        self.controls_sub = ControlsSubView::Main;
                        return true;
                    }
                    if sub.action_btn.contains(x, y) {
                        WifiService::open_wifi_settings();
                        return true;
                    }
                    for (i, net) in self.wifi_networks.clone().iter().take(5).enumerate() {
                        if sub.rows[i].contains(x, y) {
                            if net.connected {
                                let _ = self.wifi_svc.disconnect();
                            } else {
                                let _ = self.wifi_svc.connect_network(&net.ssid);
                            }
                            self.wifi_networks = self.wifi_svc.list_networks();
                            return true;
                        }
                    }
                    false
                }
                ControlsSubView::Bluetooth => {
                    let sub = self.metrics.sub_list_layout(panel, false);
                    if sub.back_btn.contains(x, y) {
                        self.controls_sub = ControlsSubView::Main;
                        return true;
                    }
                    if sub.action_btn.contains(x, y) {
                        BluetoothService::open_bluetooth_settings();
                        return true;
                    }
                    for row in sub.rows.iter().take(self.bt_devices.len().min(5)) {
                        if row.contains(x, y) {
                            BluetoothService::open_bluetooth_settings();
                            return true;
                        }
                    }
                    false
                }
                ControlsSubView::AudioMixer => {
                    let sub = self.metrics.sub_list_layout(panel, true);
                    if sub.back_btn.contains(x, y) {
                        self.controls_sub = ControlsSubView::Main;
                        return true;
                    }
                    if sub.action_btn.contains(x, y) {
                        let _ = std::process::Command::new("cmd")
                            .args(["/C", "start", "", "ms-settings:sound"])
                            .spawn();
                        return true;
                    }
                    for (i, dev) in self.audio_outputs.clone().iter().take(3).enumerate() {
                        if sub.output_chips[i].contains(x, y) {
                            if self.audio_svc.set_default_output_device(&dev.id) {
                                self.audio_outputs = self.audio_svc.list_output_devices();
                                self.app_sessions = self.audio_svc.list_app_sessions();
                            }
                            return true;
                        }
                    }
                    for i in 0..self.app_sessions.len().min(4) {
                        if sub.row_mutes[i].contains(x, y) {
                            let pid = self.app_sessions[i].pid;
                            if let Some(m) = self.audio_svc.toggle_app_mute(pid) {
                                self.app_sessions[i].muted = m;
                            }
                            return true;
                        }
                    }
                    false
                }
            },
            NotchTab::Focus => {
                let fl = self.metrics.focus_layout(panel);
                for (i, rect) in fl.mode_tabs.iter().enumerate() {
                    if rect.contains(x, y) {
                        self.focus.set_mode(FocusMode::ALL[i]);
                        return true;
                    }
                }
                if fl.start_pause_btn.contains(x, y) {
                    if !self.focus.running
                        && self.focus.mode != FocusMode::Stopwatch
                        && self.focus.remaining_secs == 0
                    {
                        self.focus.remaining_secs = self.focus.total_secs;
                    }
                    self.focus.running = !self.focus.running;
                    self.last_focus_tick = Instant::now();
                    return true;
                }
                if fl.reset_btn.contains(x, y) {
                    self.focus.reset();
                    return true;
                }
                if self.focus.mode != FocusMode::Stopwatch && fl.minus_btn.contains(x, y) {
                    self.focus.adjust_minutes(-5);
                    return true;
                }
                if self.focus.mode != FocusMode::Stopwatch && fl.plus_btn.contains(x, y) {
                    self.focus.adjust_minutes(5);
                    return true;
                }
                false
            }
            NotchTab::Calendar => {
                let cal = self.metrics.calendar_layout(panel);
                if cal.prev_month_btn.contains(x, y) {
                    self.calendar.shift_month(-1);
                    return true;
                }
                if cal.next_month_btn.contains(x, y) {
                    self.calendar.shift_month(1);
                    return true;
                }
                if cal.add_event_btn.contains(x, y) {
                    let _ = self.clipboard_svc.poll();
                    self.clipboard = self.clipboard_svc.snapshot();
                    if let Some(first) = self.clipboard.items.first() {
                        let next_id = self
                            .config
                            .calendar_events
                            .iter()
                            .map(|e| e.id)
                            .max()
                            .unwrap_or(0)
                            + 1;
                        let date = format!(
                            "{:04}-{:02}-{:02}",
                            self.calendar.selected_year,
                            self.calendar.selected_month,
                            self.calendar.selected_day
                        );
                        let raw = first.preview.trim();
                        let (time, title) = parse_quick_event_line(raw);
                        self.config.calendar_events.push(CalendarEvent {
                            id: next_id,
                            date,
                            time,
                            title,
                            reminded_10m: false,
                            reminded_now: false,
                        });
                        self.save_config();
                        return true;
                    }
                    return false;
                }
                let grid = self.calendar.month_grid();
                for (i, rect) in cal.day_cells.iter().enumerate() {
                    if rect.contains(x, y) {
                        self.calendar.select_cell(grid[i]);
                        return true;
                    }
                }
                false
            }
            NotchTab::Notes => {
                let nl = self.metrics.notes_layout(panel);
                if nl.add_from_clip_btn.contains(x, y) {
                    let _ = self.clipboard_svc.poll();
                    self.clipboard = self.clipboard_svc.snapshot();
                    if let Some(first) = self.clipboard.items.first() {
                        let next_id = self.config.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
                        self.config.notes.insert(
                            0,
                            QuickNote {
                                id: next_id,
                                text: first.preview.clone(),
                                done: false,
                            },
                        );
                        self.config.notes.truncate(20);
                        self.save_config();
                        return true;
                    }
                    return false;
                }
                if nl.clear_done_btn.contains(x, y) {
                    self.config.notes.retain(|n| !n.done);
                    self.save_config();
                    return true;
                }
                let count = self.config.notes.len().min(5);
                for i in 0..count {
                    if nl.delete_btns[i].contains(x, y) {
                        self.config.notes.remove(i);
                        self.save_config();
                        return true;
                    }
                    if nl.rows[i].contains(x, y) {
                        self.config.notes[i].done = !self.config.notes[i].done;
                        self.save_config();
                        return true;
                    }
                }
                false
            }
            NotchTab::Clipboard => {
                let cl = self.metrics.clipboard_layout(panel);
                if cl.clear_btn.contains(x, y) {
                    self.clipboard_svc.clear();
                    self.clipboard = self.clipboard_svc.snapshot();
                    return true;
                }
                for (i, rect) in cl.rows.iter().take(self.clipboard.items.len()).enumerate() {
                    if rect.contains(x, y) {
                        if self.clipboard_svc.copy_to_clipboard(i) {
                            self.clipboard = self.clipboard_svc.snapshot();
                            self.show_side_bubble(SideBubbleKind::Copied, 1800);
                        }
                        return true;
                    }
                }
                false
            }
            NotchTab::Shelf => {
                let sl = self.metrics.shelf_layout(panel);
                if sl.clear_btn.contains(x, y) {
                    self.shelf_svc.clear();
                    self.shelf = self.shelf_svc.snapshot();
                    return true;
                }
                let count = self.shelf.items.len().min(4);
                for i in 0..count {
                    if sl.remove_btns[i].contains(x, y) {
                        self.shelf_svc.remove_item(i);
                        self.shelf = self.shelf_svc.snapshot();
                        return true;
                    }
                    if sl.rows[i].contains(x, y) {
                        let _ = self.shelf_svc.open_item(i);
                        return true;
                    }
                }
                false
            }
        }
    }

    fn apply_tray_action(&mut self, action: TrayAction, window: &OverlayWindow) -> bool {
        match action {
            TrayAction::OpenSettings => {
                if let Err(e) = launch_or_focus_settings_window() {
                    warn!(error = %e, "Failed to open Settings window");
                }
                false
            }
            TrayAction::ToggleExpand => {
                self.toggle_expand();
                true
            }
            TrayAction::ToggleLiveGlass => {
                self.toggle_live_glass(window);
                true
            }
            TrayAction::TogglePreset => {
                self.toggle_preset();
                true
            }
            TrayAction::ToggleShape => {
                self.toggle_shape();
                true
            }
            TrayAction::ScreenshotWithNotchly => {
                self.capture_screenshot_with_notchly(window);
                true
            }
            TrayAction::Quit => {
                self.quit = true;
                false
            }
        }
    }

    fn capture_screenshot_with_notchly(&mut self, window: &OverlayWindow) {
        let was_live = self.controls.live_glass;
        if let Some(cap) = &self.live_capture {
            cap.set_paused(true);
        }
        window.set_exclude_from_capture(false);
        // Wait 260 ms so Windows 11's popup menu fade-out completes cleanly before BitBlt!
        std::thread::sleep(Duration::from_millis(260));

        let result = capture_primary_monitor_with_overlay(window.monitor());

        window.set_exclude_from_capture(was_live);
        if let Some(cap) = &self.live_capture {
            cap.set_paused(false);
        }

        match result {
            Ok(_) => {
                self.show_toast(
                    ToastKind::Info {
                        label: "Screenshot Saved".to_string(),
                    },
                    2200,
                );
            }
            Err(e) => {
                warn!(error = %e, "Screenshot with Notchly failed");
            }
        }
    }

    fn sync_media_from_service(&mut self) -> bool {
        if self.media_svc.generation() != self.media_gen {
            let (gen_id, mut snap) = self.media_svc.snapshot();
            self.media_gen = gen_id;
            snap.audio_level = if snap.playing {
                self.audio_svc.speaker_peak()
            } else {
                0.0
            };
            let tint = if snap.active && snap.playing {
                snap.accent_rgb
            } else {
                None
            };
            self.renderer.set_album_tint(tint);
            self.media = snap;
            self.sync_collapsed_size_if_needed();
            return true;
        }
        false
    }

    fn check_calendar_reminders(&mut self) {
        let now = Local::now();
        let today = now.format("%Y-%m-%d").to_string();
        let now_mins = (now.format("%H").to_string().parse::<i32>().unwrap_or(0) * 60)
            + now.format("%M").to_string().parse::<i32>().unwrap_or(0);
        let mut alert_title: Option<String> = None;

        for ev in &mut self.config.calendar_events {
            if ev.date != today {
                continue;
            }
            let Some((hh, mm)) = ev.time.split_once(':') else {
                continue;
            };
            let (Ok(h), Ok(m)) = (hh.parse::<i32>(), mm.parse::<i32>()) else {
                continue;
            };
            let ev_mins = h * 60 + m;
            let diff = ev_mins - now_mins;
            if (1..=10).contains(&diff) && !ev.reminded_10m {
                ev.reminded_10m = true;
                alert_title = Some(format!("In {diff}m · {}", ev.title));
            } else if diff == 0 && !ev.reminded_now {
                ev.reminded_now = true;
                alert_title = Some(ev.title.clone());
            }
        }

        if let Some(title) = alert_title {
            self.show_side_bubble(SideBubbleKind::Reminder(title), 5000);
        }
    }

    fn handle_settings_ipc(&mut self, window: &OverlayWindow) -> bool {
        let mut changed = false;
        let mut requests = Vec::new();
        if let Some(srv) = &self.ipc_server {
            while let Some(req) = srv.try_pop() {
                requests.push(req);
            }
        }
        for pending in requests {
            match pending.request.clone() {
                SettingsRequest::GetSnapshot => {
                    let mut cfg = self.config.clone();
                    cfg.startup_with_windows = is_startup_enabled();
                    let mon = window.monitor();
                    let snap = SettingsSnapshot {
                        config: cfg,
                        diagnostics: DiagnosticsSnapshot {
                            version: env!("CARGO_PKG_VERSION").to_string(),
                            ram_mb: current_process_ram_mb(),
                            cpu_percent: self.system.cpu_percent,
                            gpu_adapter: self.renderer.adapter_name().to_string(),
                            live_glass_active: self.controls.live_glass,
                            config_path: NotchConfig::default_path().display().to_string(),
                            network_requests: 0,
                            frames_rendered: self.renderer.frames_rendered(),
                            startup_registered: is_startup_enabled(),
                            monitor_width: mon.width,
                            monitor_height: mon.height,
                        },
                        wallpaper_palette: self.wallpaper_palette.clone(),
                        wallpaper_preview_data_url: self.wallpaper_preview_data_url.clone(),
                    };
                    pending.respond(SettingsResponse::Snapshot(Box::new(snap)));
                }
                SettingsRequest::ApplyConfig(new_cfg) => {
                    self.apply_live_config(*new_cfg, window);
                    changed = true;
                    pending.respond(SettingsResponse::Ack {
                        ok: true,
                        message: None,
                    });
                }
                SettingsRequest::RunAction(action) => {
                    let (resp, did_change) = self.handle_settings_action(action, window);
                    if did_change {
                        changed = true;
                    }
                    pending.respond(resp);
                }
            }
        }
        changed
    }

    fn apply_live_config(&mut self, mut new_cfg: NotchConfig, window: &OverlayWindow) {
        let prev_live = self.controls.live_glass;
        let prev_pos = self.position;

        if new_cfg.accent_from_wallpaper
            && let Some(&first_col) = self.wallpaper_palette.first()
        {
            new_cfg.accent_rgb = first_col;
        }

        self.config = new_cfg.clone();
        self.locale = self.config.parsed_locale();
        let local_now = Local::now();
        self.clock =
            ClockSnapshot::from_datetime_fmt(local_now, self.locale, self.config.use_24h_clock);

        let next_preset = self.config.parsed_preset();
        self.controls.preset = next_preset;
        self.renderer.set_preset(next_preset);
        self.renderer.set_glass_material(self.config.glass);

        let next_shape = self.config.parsed_shape();
        if self.shape != next_shape {
            self.shape = next_shape;
            self.renderer.set_shape(next_shape);
        }

        let next_pos = self.config.parsed_position();
        let mode = self.current_collapsed_mode();
        let target = self.metrics.target_rect_positioned(
            self.state,
            mode,
            self.hovered && !self.state.is_expanded(),
            self.shape,
            next_pos,
            self.config.pill_width_scale,
        );
        if next_pos != prev_pos {
            self.position = next_pos;
            window.set_anchor_position(next_pos);
            self.renderer.set_position(next_pos, target);
            self.restart_backdrop_after_move(window);
        }

        if self.config.live_glass != prev_live {
            self.toggle_live_glass(window);
        }

        self.ink = resolve_ink_for_mode(&self.config.theme_mode, self.last_backdrop_lum);

        if !self.config.enabled_tabs[self.active_tab.index()]
            && let Some((idx, _)) = self
                .config
                .enabled_tabs
                .iter()
                .enumerate()
                .find(|(_, on)| **on)
        {
            self.active_tab = NotchTab::ALL[idx];
        }

        self.renderer.set_pill_target(
            target,
            self.state.is_expanded(),
            self.metrics.expanded_radius,
        );
        self.animating = true;
        self.last_step = Instant::now();
        self.sync_effective_visibility(window);

        if let Err(e) = new_cfg.save_default() {
            warn!(error = %e, "Failed to persist live Settings config");
        }
    }

    fn handle_settings_action(
        &mut self,
        action: SettingsAction,
        window: &OverlayWindow,
    ) -> (SettingsResponse, bool) {
        match action {
            SettingsAction::PreviewBubble(kind) => {
                if self.state.is_expanded() {
                    self.toggle_expand();
                }
                match kind.as_str() {
                    "volume" => {
                        self.show_toast(
                            ToastKind::Volume {
                                percent: (self.controls.volume * 100.0).round() as u8,
                                muted: self.controls.muted,
                            },
                            2400,
                        );
                    }
                    "battery" => {
                        self.show_toast(
                            ToastKind::Battery {
                                percent: self.system.battery.percent.max(82),
                                charging: true,
                            },
                            2600,
                        );
                    }
                    _ => {
                        let bubble = match kind.as_str() {
                            "mic" => SideBubbleKind::PrivacyMic("Discord".to_string()),
                            "cam" => SideBubbleKind::PrivacyCam("Camera".to_string()),
                            "download" => SideBubbleKind::Download("Notchly.zip".to_string()),
                            "copied" => SideBubbleKind::Copied,
                            "reminder" => SideBubbleKind::Reminder("In 10m · Stand-up".to_string()),
                            _ => SideBubbleKind::CapsLock(true),
                        };
                        self.show_side_bubble(bubble, 3200);
                    }
                }
                self.sync_effective_visibility(window);
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: Some("Previewing on Dynamic Island".into()),
                    },
                    true,
                )
            }
            SettingsAction::ExpandTab(idx) => {
                if let Some(tab) = NotchTab::ALL.get(idx as usize) {
                    self.active_tab = *tab;
                    self.controls_sub = ControlsSubView::Main;
                    if !self.state.is_expanded() {
                        self.toggle_expand();
                    }
                    self.sync_effective_visibility(window);
                }
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: None,
                    },
                    true,
                )
            }
            SettingsAction::CollapseNotch => {
                if self.state.is_expanded() {
                    self.pinned = false;
                    self.toggle_expand();
                }
                self.sync_effective_visibility(window);
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: None,
                    },
                    true,
                )
            }
            SettingsAction::ResetPosition => {
                let mut next = self.config.clone();
                next.set_position(NotchPosition::TopCenter);
                next.pill_width_scale = 1.0;
                self.apply_live_config(next, window);
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: Some("Reset to Top Center".into()),
                    },
                    true,
                )
            }
            SettingsAction::OpenConfigFolder => {
                if let Some(dir) = NotchConfig::default_path().parent() {
                    let _ = std::fs::create_dir_all(dir);
                    open_folder_in_explorer(dir);
                }
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: None,
                    },
                    false,
                )
            }
            SettingsAction::TakeScreenshot => {
                self.capture_screenshot_with_notchly(window);
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: Some("Screenshot saved & copied".into()),
                    },
                    true,
                )
            }
            SettingsAction::ResetDefaults => {
                let fresh = NotchConfig {
                    notes: self.config.notes.clone(),
                    calendar_events: self.config.calendar_events.clone(),
                    ..Default::default()
                };
                self.apply_live_config(fresh, window);
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: Some("Restored factory defaults".into()),
                    },
                    true,
                )
            }
            SettingsAction::ClearCalendarEvents => {
                self.config.calendar_events.clear();
                self.save_config();
                (
                    SettingsResponse::Ack {
                        ok: true,
                        message: Some("Removed imported calendar events".into()),
                    },
                    true,
                )
            }
            SettingsAction::SetStartup(enable) => match set_startup_enabled(enable) {
                Ok(()) => {
                    self.config.startup_with_windows = enable;
                    self.save_config();
                    (
                        SettingsResponse::Ack {
                            ok: true,
                            message: Some(if enable {
                                "Notchly will start with Windows".into()
                            } else {
                                "Removed from Windows startup".into()
                            }),
                        },
                        false,
                    )
                }
                Err(e) => (SettingsResponse::Error(e), false),
            },
        }
    }

    fn check_auto_quit(&mut self) {
        if let Some(limit) = self.quit_after
            && self.started_at.elapsed() >= limit
        {
            info!(
                frames_rendered = self.renderer.frames_rendered(),
                elapsed_ms = self.started_at.elapsed().as_millis(),
                "Smoke-test duration reached; exiting cleanly"
            );
            self.quit = true;
        }
    }
}

fn parse_quick_event_line(raw: &str) -> (String, String) {
    let mut parts = raw.splitn(2, ' ');
    if let (Some(first), Some(rest)) = (parts.next(), parts.next())
        && let Some((h, m)) = first.split_once(':')
        && let (Ok(hh), Ok(mm)) = (h.parse::<u32>(), m.parse::<u32>())
        && hh < 24
        && mm < 60
    {
        return (format!("{hh:02}:{mm:02}"), rest.trim().to_string());
    }
    ("All day".to_string(), raw.to_string())
}

impl OverlayCallbacks for NotchApp {
    fn hit_rect(&self) -> RectF {
        let pill = self.renderer.current_pill_rect();
        if self.side_bubble.is_some() && !self.state.is_expanded() {
            let b = self.renderer.current_bubble_rect();
            let right = pill.right().max(b.right());
            let bottom = pill.bottom().max(b.bottom());
            return RectF::new(pill.x, pill.y, right - pill.x, bottom - pill.y);
        }
        pill
    }

    fn on_event(&mut self, event: OverlayEvent, window: &OverlayWindow) -> (bool, TimerSchedule) {
        self.check_auto_quit();
        if self.quit {
            return (false, TimerSchedule::idle(1000));
        }

        match event {
            OverlayEvent::PointerMove { x, y } => {
                if self.drag_target != DragTarget::None {
                    let changed = self.apply_drag(x, false);
                    return (changed, self.desired_schedule(self.animating));
                }

                if self.state.is_expanded() {
                    if self.animating {
                        return (false, self.desired_schedule(true));
                    }
                    let next_hover = self.compute_hover(x, y);
                    let changed = next_hover != self.hover_item;
                    self.hover_item = next_hover;
                    return (changed, self.desired_schedule(self.animating));
                }

                let inside = self.renderer.current_pill_rect().contains(x, y);
                if inside != self.hovered {
                    self.hovered = inside;
                    if inside && self.config.expand_on_hover && !self.state.is_expanded() {
                        self.toggle_expand();
                        return (true, self.desired_schedule(true));
                    }
                    let mode = self.current_collapsed_mode();
                    let target = self.metrics.target_rect_positioned(
                        NotchState::Collapsed,
                        mode,
                        inside,
                        self.shape,
                        self.position,
                        self.config.pill_width_scale,
                    );
                    self.renderer.set_collapsed_target(target);
                    self.animating = true;
                    self.last_step = Instant::now();
                    return (true, self.desired_schedule(true));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::PointerLeave => {
                self.drag_target = DragTarget::None;
                let mut changed = false;
                if self.hover_item != HoverItem::None {
                    self.hover_item = HoverItem::None;
                    changed = true;
                }
                if !self.state.is_expanded() && self.hovered {
                    self.hovered = false;
                    let mode = self.current_collapsed_mode();
                    let target = self.metrics.target_rect_positioned(
                        NotchState::Collapsed,
                        mode,
                        false,
                        self.shape,
                        self.position,
                        self.config.pill_width_scale,
                    );
                    self.renderer.set_collapsed_target(target);
                    self.animating = true;
                    self.last_step = Instant::now();
                    changed = true;
                }
                if self.config.auto_hide && !self.state.is_expanded() {
                    self.auto_hide_leave_at = Some(Instant::now() + Duration::from_millis(550));
                }
                (changed, self.desired_schedule(self.animating))
            }
            OverlayEvent::LeftDown { x, y } => {
                let cur = self.renderer.current_pill_rect();
                if !cur.contains(x, y) {
                    return (false, self.desired_schedule(self.animating));
                }
                self.pointer_down_inside = true;

                if self.state.is_expanded() {
                    let panel = self.metrics.target_rect_positioned(
                        NotchState::Expanded,
                        CollapsedMode::Clock,
                        false,
                        self.shape,
                        self.position,
                        self.config.pill_width_scale,
                    );
                    match self.active_tab {
                        NotchTab::Controls => match self.controls_sub {
                            ControlsSubView::Main => {
                                let cl = self.metrics.controls_layout(panel);
                                if cl.volume_slider.contains(x, y) {
                                    self.drag_target = DragTarget::VolumeSliderControls;
                                    let _ = self.apply_drag(x, true);
                                    return (true, self.desired_schedule(self.animating));
                                }
                                if cl.brightness_slider.contains(x, y) {
                                    self.drag_target = DragTarget::BrightnessSlider;
                                    let _ = self.apply_drag(x, true);
                                    return (true, self.desired_schedule(self.animating));
                                }
                            }
                            ControlsSubView::AudioMixer => {
                                let sub = self.metrics.sub_list_layout(panel, true);
                                for (i, slider) in sub
                                    .row_sliders
                                    .iter()
                                    .enumerate()
                                    .take(self.app_sessions.len().min(4))
                                {
                                    if slider.contains(x, y) {
                                        self.drag_target = DragTarget::AppMixerSlider(i);
                                        let _ = self.apply_drag(x, true);
                                        return (true, self.desired_schedule(self.animating));
                                    }
                                }
                            }
                            _ => {}
                        },
                        NotchTab::Media => {
                            let ml = self.metrics.media_layout(panel);
                            if ml.scrubber.contains(x, y) && self.media.has_timeline {
                                self.drag_target = DragTarget::MediaScrubber;
                                let _ = self.apply_drag(x, true);
                                return (true, self.desired_schedule(self.animating));
                            }
                            if ml.vol_slider.contains(x, y) {
                                self.drag_target = DragTarget::VolumeSliderMedia;
                                let _ = self.apply_drag(x, true);
                                return (true, self.desired_schedule(self.animating));
                            }
                        }
                        _ => {}
                    }
                    return (false, self.desired_schedule(self.animating));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::LeftUp { x, y } => {
                let prev_drag = self.drag_target;
                self.drag_target = DragTarget::None;
                if !self.pointer_down_inside {
                    return (false, self.desired_schedule(self.animating));
                }
                self.pointer_down_inside = false;

                if prev_drag != DragTarget::None {
                    return (true, self.desired_schedule(self.animating));
                }

                if !self.state.is_expanded() {
                    if self.renderer.current_pill_rect().contains(x, y) {
                        self.toggle_expand();
                        return (true, self.desired_schedule(true));
                    }
                    return (false, self.desired_schedule(self.animating));
                }

                if self.state.is_expanded() {
                    let handled = self.handle_expanded_click(x, y, window);
                    return (handled, self.desired_schedule(self.animating));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::RightUp { x, y } => {
                if self.renderer.current_pill_rect().contains(x, y)
                    && let Some(tray) = &self.tray
                    && let Some(action) = tray.handle_message(
                        WM_RBUTTONUP_MSG,
                        self.controls.live_glass,
                        self.controls.preset == GlassPreset::Clear,
                    )
                {
                    let changed = self.apply_tray_action(action, window);
                    return (changed, self.desired_schedule(self.animating));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::ScrollWheel { delta } => {
                let step = if delta > 0 { 0.04 } else { -0.04 };
                let (vol, muted) = self.audio_svc.adjust_master_volume(step);
                self.controls.volume = vol;
                self.controls.muted = muted;
                let pct = (vol * 100.0).round() as u8;
                if self.config.bubble_volume_hud && !self.state.is_expanded() {
                    self.show_toast(
                        ToastKind::Volume {
                            percent: pct,
                            muted,
                        },
                        1800,
                    );
                }
                (true, self.desired_schedule(self.animating))
            }
            OverlayEvent::FilesDropped(paths) => {
                // Auto-import any dropped `.ics` calendar files cleanly!
                let mut imported_events = 0usize;
                let mut other_paths = Vec::new();
                for p in paths {
                    if p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("ics"))
                    {
                        if let Ok(text) = std::fs::read_to_string(&p) {
                            let start_id = self
                                .config
                                .calendar_events
                                .iter()
                                .map(|e| e.id)
                                .max()
                                .unwrap_or(0)
                                + 1;
                            let parsed = parse_ics_events(&text, start_id);
                            imported_events += parsed.len();
                            self.config.calendar_events.extend(parsed);
                        }
                    } else {
                        other_paths.push(p);
                    }
                }
                if imported_events > 0 {
                    self.save_config();
                    self.active_tab = NotchTab::Calendar;
                    if !self.state.is_expanded() {
                        self.show_side_bubble(
                            SideBubbleKind::Info(format!("+{imported_events} events")),
                            2800,
                        );
                    }
                    return (true, self.desired_schedule(self.animating));
                }
                if self.shelf_svc.add_paths(&other_paths) {
                    self.shelf = self.shelf_svc.snapshot();
                    self.active_tab = NotchTab::Shelf;
                    if !self.state.is_expanded() {
                        self.toggle_expand();
                    }
                    return (true, self.desired_schedule(self.animating));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::EscapePressed => {
                if self.state.is_expanded() {
                    if self.controls_sub != ControlsSubView::Main {
                        self.controls_sub = ControlsSubView::Main;
                        return (true, self.desired_schedule(self.animating));
                    }
                    self.pinned = false;
                    self.toggle_expand();
                    return (true, self.desired_schedule(true));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::FocusLost => {
                if self.state.is_expanded() && !self.pinned {
                    self.toggle_expand();
                    return (true, self.desired_schedule(true));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::AnimationTick => (true, self.desired_schedule(true)),
            OverlayEvent::ClockTick => {
                let mut changed = false;
                let local_now = Local::now();
                let next_clock = ClockSnapshot::from_datetime_fmt(
                    local_now,
                    self.locale,
                    self.config.use_24h_clock,
                );
                if next_clock != self.clock {
                    self.clock = next_clock;
                    self.calendar.sync_today(local_now.date_naive());
                    changed = true;
                }
                if let Some((_, expires)) = &self.toast
                    && Instant::now() >= *expires
                {
                    self.toast = None;
                    self.sync_collapsed_size_if_needed();
                    self.sync_effective_visibility(window);
                    changed = true;
                }
                if let Some((_, expires)) = &self.side_bubble
                    && Instant::now() >= *expires
                {
                    self.dismiss_side_bubble();
                    self.sync_effective_visibility(window);
                    changed = true;
                }
                if self.focus.running
                    && self.last_focus_tick.elapsed() >= Duration::from_millis(900)
                {
                    self.last_focus_tick = Instant::now();
                    if self.focus.tick_one_second() {
                        self.show_toast(
                            ToastKind::Info {
                                label: "Focus Complete".to_string(),
                            },
                            3000,
                        );
                    }
                    changed = true;
                }
                if self.media.playing && self.sync_media_from_service() {
                    changed = true;
                }
                (changed, self.desired_schedule(self.animating))
            }
            OverlayEvent::LiveTick => {
                if self.animating || self.hidden_by_fullscreen {
                    return (false, self.desired_schedule(self.animating));
                }

                let mut changed = false;
                if let Some(cap) = &mut self.live_capture
                    && let Some(live) = cap.try_take_frame()
                {
                    self.last_backdrop_lum = live.pill_luminance;
                    self.ink =
                        resolve_ink_for_mode(&self.config.theme_mode, self.last_backdrop_lum);
                    self.renderer.update_backdrop_rgba(
                        live.width,
                        live.height,
                        &live.rgba,
                        self.ink.dark_backdrop,
                    );
                    changed = true;
                }
                if self.drain_controls_updates() {
                    changed = true;
                }
                if self.config.bubble_lock_keys
                    && !self.state.is_expanded()
                    && let Some(lock_bubble) = self.watchers.poll_lock_keys()
                {
                    self.show_side_bubble(lock_bubble, 2000);
                    changed = true;
                }
                if self.media.active
                    && self.media.playing
                    && self.last_eq_tick.elapsed() >= Duration::from_millis(66)
                {
                    self.last_eq_tick = Instant::now();
                    self.media.audio_level = self.audio_svc.speaker_peak();
                    self.eq_phase = self.eq_phase.wrapping_add(1);
                    changed = true;
                }
                (changed, self.desired_schedule(self.animating))
            }
            OverlayEvent::ServiceTick => {
                let mut changed = false;

                if self.config.auto_hide
                    && let Some(deadline) = self.auto_hide_leave_at
                    && Instant::now() >= deadline
                {
                    self.auto_hide_leave_at = None;
                    self.auto_hide_peeking = false;
                    self.sync_effective_visibility(window);
                }
                let fs = self.config.fullscreen_auto_hide && self.fullscreen.is_fullscreen_active();
                if fs != self.hidden_by_fullscreen {
                    self.hidden_by_fullscreen = fs;
                    self.sync_effective_visibility(window);
                    info!(
                        fullscreen = fs,
                        "Toggled Notch visibility for fullscreen app"
                    );
                    return (false, self.desired_schedule(self.animating));
                }
                if self.hidden_by_fullscreen || !self.config.island_enabled {
                    return (false, self.desired_schedule(self.animating));
                }

                if self.sync_media_from_service() {
                    changed = true;
                }

                if self.drain_controls_updates() {
                    changed = true;
                }

                if self.clipboard_svc.poll() {
                    self.clipboard = self.clipboard_svc.snapshot();
                    if self.state.is_expanded() && self.active_tab == NotchTab::Clipboard {
                        changed = true;
                    }
                }

                // Live Watchers: Downloads & Privacy Dots (Mic/Cam) + Calendar Reminders
                if self.config.bubble_downloads
                    && let Some(dl_name) = self.watchers.poll_downloads()
                {
                    self.show_side_bubble(SideBubbleKind::Download(dl_name), 3500);
                    changed = true;
                }
                if self.config.bubble_privacy_dots {
                    let privacy = self.watchers.poll_privacy();
                    let privacy_label = privacy.cam_app.clone().or_else(|| privacy.mic_app.clone());
                    if privacy_label != self.last_privacy_label {
                        self.last_privacy_label = privacy_label.clone();
                        if let Some(app) = privacy.cam_app {
                            self.show_side_bubble(SideBubbleKind::PrivacyCam(app), 4000);
                            changed = true;
                        } else if let Some(app) = privacy.mic_app {
                            self.show_side_bubble(SideBubbleKind::PrivacyMic(app), 4000);
                            changed = true;
                        }
                    }
                }
                if self.config.bubble_reminders {
                    self.check_calendar_reminders();
                }

                if let Some(bat) = self.power_svc.poll_event() {
                    self.system.battery = bat;
                    if self.config.bubble_battery && !self.state.is_expanded() {
                        self.show_toast(
                            ToastKind::Battery {
                                percent: bat.percent,
                                charging: bat.charging,
                            },
                            2800,
                        );
                    }
                    changed = true;
                }

                if self.state.is_expanded() && self.active_tab == NotchTab::System {
                    let bat = self.power_svc.sample();
                    self.system = self.system_mon.sample(bat);
                    changed = true;
                }

                if self.state.is_expanded()
                    && self.active_tab == NotchTab::Controls
                    && self.controls_sub == ControlsSubView::AudioMixer
                    && !matches!(self.drag_target, DragTarget::AppMixerSlider(_))
                {
                    self.app_sessions = self.audio_svc.list_app_sessions();
                    changed = true;
                }

                if self.state.is_expanded()
                    && matches!(self.active_tab, NotchTab::Controls | NotchTab::Media)
                    && !matches!(
                        self.drag_target,
                        DragTarget::VolumeSliderControls | DragTarget::VolumeSliderMedia
                    )
                {
                    let (v, m) = self.audio_svc.master_volume();
                    if (v - self.controls.volume).abs() > 0.005 || m != self.controls.muted {
                        self.controls.volume = v;
                        self.controls.muted = m;
                        changed = true;
                    }
                }

                (changed, self.desired_schedule(self.animating))
            }
            OverlayEvent::TopEdgePeek(at_edge) => {
                if !self.config.auto_hide
                    || !self.config.island_enabled
                    || self.hidden_by_fullscreen
                {
                    return (false, self.desired_schedule(self.animating));
                }
                if at_edge {
                    self.auto_hide_leave_at = None;
                    if !self.auto_hide_peeking {
                        self.auto_hide_peeking = true;
                        self.sync_effective_visibility(window);
                        return (true, self.desired_schedule(self.animating));
                    }
                } else if self.auto_hide_peeking && !self.hovered && !self.state.is_expanded() {
                    if self.auto_hide_leave_at.is_none() {
                        self.auto_hide_leave_at = Some(Instant::now() + Duration::from_millis(550));
                    } else if let Some(t) = self.auto_hide_leave_at
                        && Instant::now() >= t
                    {
                        self.auto_hide_leave_at = None;
                        self.auto_hide_peeking = false;
                        self.sync_effective_visibility(window);
                    }
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::SettingsIpc => {
                let changed = self.handle_settings_ipc(window);
                (changed, self.desired_schedule(self.animating))
            }
            OverlayEvent::TrayMessage { lparam } => {
                if let Some(tray) = &self.tray
                    && let Some(action) = tray.handle_message(
                        lparam,
                        self.controls.live_glass,
                        self.controls.preset == GlassPreset::Clear,
                    )
                {
                    let changed = self.apply_tray_action(action, window);
                    return (changed, self.desired_schedule(self.animating));
                }
                (false, self.desired_schedule(self.animating))
            }
            OverlayEvent::WallpaperChanged | OverlayEvent::DisplayChanged => {
                let wp_theme = extract_wallpaper_theme(window.monitor());
                self.wallpaper_palette = wp_theme.palette;
                self.wallpaper_preview_data_url = wp_theme.preview_data_url;
                let mut changed = false;
                if self.config.accent_from_wallpaper
                    && let Some(&first_col) = self.wallpaper_palette.first()
                {
                    self.config.accent_rgb = first_col;
                    changed = true;
                }
                if !self.controls.live_glass {
                    self.reload_wallpaper(window);
                    changed = true;
                }
                (changed, self.desired_schedule(self.animating))
            }
        }
    }

    fn render(&mut self, _window: &OverlayWindow) -> TimerSchedule {
        let _ = self.drain_controls_updates();
        let now = Instant::now();
        let dt = (now - self.last_step)
            .as_secs_f32()
            .clamp(1.0 / 240.0, 1.0 / 30.0);
        self.last_step = now;
        let still_animating = self.renderer.step(dt);
        self.animating = still_animating;

        let cur_pill = self.renderer.current_pill_rect();
        let expand_t = self.expand_progress(cur_pill);

        let col_model = if expand_t < 0.85 {
            Some(self.build_collapsed_model())
        } else {
            None
        };
        let exp_model = if expand_t > 0.15 || self.state.is_expanded() {
            Some(self.build_expanded_model())
        } else {
            None
        };

        self.renderer
            .sync_ui_caches(col_model.as_ref(), exp_model.as_ref(), &self.metrics);
        self.renderer.render_frame(expand_t);

        if !still_animating
            && let Some(path) = self.dump_frame.take()
            && let Err(e) = self.renderer.dump_frame_png(expand_t, &path)
        {
            error!(error = %e, "Failed to dump diagnostic PNG");
        }

        self.desired_schedule(still_animating)
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = parse_cli();

    // Isolated on-demand WebView2 Settings child process (0 MB WebView2 RAM in the 24/7 daemon!).
    if cli.settings_ui {
        if let Err(e) = notchly_settings_host::run_settings_window(cli.quit_after_secs) {
            error!(error = %e, "Settings window exited with error");
        }
        return;
    }

    // Enforce single-instance guard for interactive sessions (allow parallel smoke/dump tests).
    let _instance_guard = if cli.dump_frame.is_none() && cli.quit_after_secs.is_none() {
        match SingleInstanceGuard::acquire() {
            Some(g) => Some(g),
            None => {
                info!("Notchly is already running; exiting duplicate instance cleanly");
                return;
            }
        }
    } else {
        None
    };

    let config = NotchConfig::load_default();
    let metrics = NotchMetrics::default();

    let window = match OverlayWindow::create(metrics.canvas_width, metrics.canvas_height) {
        Ok(w) => w,
        Err(e) => {
            error!(error = %e, "Failed to create Notchly overlay window");
            return;
        }
    };

    let app = match NotchApp::new(&window, config, cli) {
        Ok(a) => a,
        Err(e) => {
            error!(error = %e, "Failed to initialize Notchly");
            return;
        }
    };

    info!(
        "Notchly running — Left-click pill to expand (8 tabs + Wi-Fi/BT/Mixer sheets + Settings gear), Scroll for volume, Drop files/.ics, Right-click or Tray for menu"
    );
    window.run(Box::new(app));
}

fn resolve_ink_for_mode(mode: &str, lum: f32) -> InkPalette {
    match mode {
        "dark" => InkPalette::from_backdrop_luminance(0.05),
        "light" => InkPalette::from_backdrop_luminance(0.95),
        _ => InkPalette::from_backdrop_luminance(lum),
    }
}
