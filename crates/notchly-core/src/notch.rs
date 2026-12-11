//! Apple HIG-aligned Notch geometry, concentric corner metrics, multi-shape support (`Capsule` / `Notch`),
//! Smooth-Union Side Bubble bounds, and pixel-exact interactive layouts for all 8 Dynamic Island tabs
//! plus inline Controls detail sheets (Wi-Fi Picker, Bluetooth Picker, Per-App Audio Mixer).

/// Axis-aligned rectangle in logical points (top-left origin, y down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.width * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.height * 0.5
    }

    /// Normalized horizontal fraction (`0.0..=1.0`) for slider/scrubber interactions.
    pub fn fraction_x(&self, px: f32) -> f32 {
        if self.width <= 1e-4 {
            0.0
        } else {
            ((px - self.x) / self.width).clamp(0.0, 1.0)
        }
    }
}

/// Visual Liquid Glass preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassPreset {
    /// Balanced optical frost + smooth rim refraction (Apple `Glass.regular`).
    Frosted,
    /// High optical clarity + crisp refractive bevel (Apple `Glass.clear`).
    Clear,
}

impl GlassPreset {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Frosted => Self::Clear,
            Self::Clear => Self::Frosted,
        }
    }
}

/// Physical silhouette profile of the Notch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotchShape {
    /// Floating iPhone-style pill with `6 pt` top breathing room.
    #[default]
    Capsule,
    /// Flush MacBook Pro top-bezel notch (`y = 0`, rounded bottom corners).
    Notch,
}

impl NotchShape {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Capsule => Self::Notch,
            Self::Notch => Self::Capsule,
        }
    }
}

/// Interactive state of the Notch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotchState {
    Collapsed,
    Expanded,
}

/// Screen anchor position of the Dynamic Island / Notch along the top edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NotchPosition {
    TopLeft,
    #[default]
    TopCenter,
    TopRight,
}

impl NotchPosition {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopCenter => "top_center",
            Self::TopRight => "top_right",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "top_left" | "left" => Self::TopLeft,
            "top_right" | "right" => Self::TopRight,
            _ => Self::TopCenter,
        }
    }
}

impl NotchState {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Collapsed => Self::Expanded,
            Self::Expanded => Self::Collapsed,
        }
    }

    pub const fn is_expanded(self) -> bool {
        matches!(self, Self::Expanded)
    }
}

/// What the compact collapsed pill is currently displaying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollapsedMode {
    Clock,
    Media,
    Focus,
    Toast,
}

/// Active tab inside the expanded Dynamic Island (8 WinOrbit-parity Lucide icon tabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotchTab {
    Media,
    System,
    Controls,
    Focus,
    Calendar,
    Notes,
    Clipboard,
    Shelf,
}

impl NotchTab {
    pub const ALL: [Self; 8] = [
        Self::Media,
        Self::System,
        Self::Controls,
        Self::Focus,
        Self::Calendar,
        Self::Notes,
        Self::Clipboard,
        Self::Shelf,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Media => 0,
            Self::System => 1,
            Self::Controls => 2,
            Self::Focus => 3,
            Self::Calendar => 4,
            Self::Notes => 5,
            Self::Clipboard => 6,
            Self::Shelf => 7,
        }
    }
}

/// Generous Apple-proportioned layout constants in logical points.
/// Wide `600 × 330 pt` canvas reserves breathing room for concave MacBook Notch ears + Side Bubble!
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotchMetrics {
    pub canvas_width: f32,
    pub canvas_height: f32,
    pub top_margin: f32,
    pub collapsed_clock_width: f32,
    pub collapsed_clock_height: f32,
    pub collapsed_media_width: f32,
    pub collapsed_media_height: f32,
    pub collapsed_focus_width: f32,
    pub collapsed_focus_height: f32,
    pub collapsed_toast_width: f32,
    pub collapsed_toast_height: f32,
    pub hover_grow_x: f32,
    pub hover_grow_y: f32,
    pub expanded_width: f32,
    pub expanded_height: f32,
    pub expanded_radius: f32,
    pub outer_margin: f32,
}

impl Default for NotchMetrics {
    fn default() -> Self {
        Self {
            canvas_width: 600.0,
            canvas_height: 330.0,
            top_margin: 6.0,
            collapsed_clock_width: 200.0,
            collapsed_clock_height: 32.0,
            collapsed_media_width: 256.0,
            collapsed_media_height: 32.0,
            collapsed_focus_width: 206.0,
            collapsed_focus_height: 32.0,
            collapsed_toast_width: 236.0,
            collapsed_toast_height: 32.0,
            hover_grow_x: 8.0,
            hover_grow_y: 2.0,
            expanded_width: 524.0,
            expanded_height: 274.0,
            expanded_radius: 26.0,
            outer_margin: 14.0,
        }
    }
}

/// Top 8-icon tab rail + right-aligned Settings / Pin / Glass / Collapse action icons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabBarLayout {
    pub track: RectF,
    pub tabs: [RectF; 8],
    pub settings_btn: RectF,
    pub pin_btn: RectF,
    pub glass_btn: RectF,
    pub collapse_btn: RectF,
}

/// Hitboxes for Tab 1 (Media / Now Playing).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaLayout {
    pub artwork: RectF,
    pub scrubber: RectF,
    pub back_10_btn: RectF,
    pub prev_btn: RectF,
    pub play_btn: RectF,
    pub next_btn: RectF,
    pub fwd_10_btn: RectF,
    pub vol_mute_btn: RectF,
    pub vol_slider: RectF,
}

/// Hitboxes for Tab 2 (System Monitor — 6 sparkline cards in a 3×2 grid).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLayout {
    pub cards: [RectF; 6],
}

/// Hitboxes for Tab 3 (Control Center — Volume + Mixer button, Brightness, and 8 quick tiles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlsLayout {
    pub volume_mute_btn: RectF,
    pub volume_slider: RectF,
    pub mixer_btn: RectF,
    pub brightness_icon_rect: RectF,
    pub brightness_slider: RectF,
    /// `[Wi-Fi, Bluetooth, Dark Mode, Keep Awake, Mic, Focus, Live Glass, Glass/Shape]`
    pub tiles: [RectF; 8],
    /// Sub-chevron click area on the right side of the Wi-Fi tile to open the Wi-Fi network picker.
    pub wifi_picker_btn: RectF,
    /// Sub-chevron click area on the right side of the Bluetooth tile to open the Bluetooth device picker.
    pub bt_picker_btn: RectF,
}

/// Hitboxes for inline Controls Detail Sheets (Wi-Fi Networks, Bluetooth Devices, Audio Mixer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubListLayout {
    pub back_btn: RectF,
    pub action_btn: RectF,
    pub rows: [RectF; 5],
    /// Optional per-row slider rect (used by Per-App Audio Mixer rows).
    pub row_sliders: [RectF; 5],
    /// Optional per-row mute button (used by Per-App Audio Mixer rows).
    pub row_mutes: [RectF; 5],
    /// Top output device chips (used by Audio Mixer sub-view).
    pub output_chips: [RectF; 3],
}

/// Hitboxes for Tab 4 (Focus — circular ring + 3 modes + Start/Reset/-/+).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusLayout {
    pub ring_rect: RectF,
    pub mode_track: RectF,
    pub mode_tabs: [RectF; 3],
    pub start_pause_btn: RectF,
    pub reset_btn: RectF,
    pub minus_btn: RectF,
    pub plus_btn: RectF,
}

/// Hitboxes for Tab 5 (Calendar — today summary + local events + 6×7 interactive month grid).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarLayout {
    pub left_pane: RectF,
    pub grid_pane: RectF,
    pub prev_month_btn: RectF,
    pub next_month_btn: RectF,
    pub add_event_btn: RectF,
    pub day_cells: [RectF; 42],
}

/// Hitboxes for Tab 6 (Quick Notes — persisted local checklist).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotesLayout {
    pub add_from_clip_btn: RectF,
    pub clear_done_btn: RectF,
    pub rows: [RectF; 5],
    pub delete_btns: [RectF; 5],
}

/// Hitboxes for Tab 7 (Clipboard History).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipboardLayout {
    pub clear_btn: RectF,
    pub rows: [RectF; 5],
}

/// Hitboxes for Tab 8 (File Shelf).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShelfLayout {
    pub drop_zone: RectF,
    pub clear_btn: RectF,
    pub rows: [RectF; 4],
    pub remove_btns: [RectF; 4],
}

impl NotchMetrics {
    /// Target pill/panel rectangle centered horizontally inside the overlay canvas.
    pub fn target_rect(&self, state: NotchState, mode: CollapsedMode, hovered: bool) -> RectF {
        self.target_rect_shaped(state, mode, hovered, NotchShape::Capsule)
    }

    /// Shape-aware target rectangle (`NotchShape::Notch` anchors flush at `y = 0`).
    pub fn target_rect_shaped(
        &self,
        state: NotchState,
        mode: CollapsedMode,
        hovered: bool,
        shape: NotchShape,
    ) -> RectF {
        self.target_rect_scaled(state, mode, hovered, shape, 1.0)
    }

    /// Shape- and width-scale-aware target rectangle (centered default).
    pub fn target_rect_scaled(
        &self,
        state: NotchState,
        mode: CollapsedMode,
        hovered: bool,
        shape: NotchShape,
        width_scale: f32,
    ) -> RectF {
        self.target_rect_positioned(
            state,
            mode,
            hovered,
            shape,
            NotchPosition::TopCenter,
            width_scale,
        )
    }

    /// Position-, shape-, and width-scale-aware target rectangle (`TopLeft`, `TopCenter`, `TopRight`).
    pub fn target_rect_positioned(
        &self,
        state: NotchState,
        mode: CollapsedMode,
        hovered: bool,
        shape: NotchShape,
        position: NotchPosition,
        width_scale: f32,
    ) -> RectF {
        let scale = width_scale.clamp(0.85, 1.35);
        let (w, h) = match state {
            NotchState::Collapsed => {
                let (bw, bh) = match mode {
                    CollapsedMode::Clock => {
                        (self.collapsed_clock_width, self.collapsed_clock_height)
                    }
                    CollapsedMode::Media => {
                        (self.collapsed_media_width, self.collapsed_media_height)
                    }
                    CollapsedMode::Focus => {
                        (self.collapsed_focus_width, self.collapsed_focus_height)
                    }
                    CollapsedMode::Toast => {
                        (self.collapsed_toast_width, self.collapsed_toast_height)
                    }
                };
                // Give MacBook Notch a subtly wider presence on the top bezel.
                let shape_bonus = if shape == NotchShape::Notch {
                    12.0
                } else {
                    0.0
                };
                let scaled_w = ((bw + shape_bonus) * scale).min(self.canvas_width - 140.0);
                if hovered {
                    (scaled_w + self.hover_grow_x, bh + self.hover_grow_y)
                } else {
                    (scaled_w, bh)
                }
            }
            NotchState::Expanded => (self.expanded_width, self.expanded_height),
        };
        let top_y = match shape {
            NotchShape::Capsule => self.top_margin,
            NotchShape::Notch => 0.0,
        };
        let side_margin = match shape {
            NotchShape::Capsule => 10.0,
            NotchShape::Notch => 0.0,
        };
        let x = match position {
            NotchPosition::TopLeft => side_margin,
            NotchPosition::TopCenter => (self.canvas_width - w) * 0.5,
            NotchPosition::TopRight => (self.canvas_width - side_margin - w).max(0.0),
        };
        RectF::new(x, top_y, w, h)
    }

    /// Detached Smooth-Union Side Bubble target beside the collapsed pill (centered default).
    pub fn side_bubble_rect(&self, pill: RectF, width: f32) -> RectF {
        self.side_bubble_rect_positioned(pill, width, NotchPosition::TopCenter)
    }

    /// Position-aware Smooth-Union Side Bubble: opens to the right on TopLeft/TopCenter,
    /// and automatically flips to the left on TopRight so it never clips off the monitor edge.
    pub fn side_bubble_rect_positioned(
        &self,
        pill: RectF,
        width: f32,
        position: NotchPosition,
    ) -> RectF {
        let h = pill.height.clamp(28.0, 32.0);
        // When docked flush at y=0 (MacBook Notch), leave extra clearance past the 12 pt concave
        // flared ear and inset the floating bubble 4 pt below the monitor bezel.
        let is_top_flush = pill.y < 1.0;
        let gap = if is_top_flush { 20.0 } else { 10.0 };
        let y = if is_top_flush {
            4.0
        } else {
            pill.y + (pill.height - h) * 0.5
        };
        match position {
            NotchPosition::TopRight => {
                let max_w = (pill.x - gap - 10.0).max(40.0);
                let w = width.min(max_w);
                RectF::new(pill.x - gap - w, y, w, h)
            }
            NotchPosition::TopLeft | NotchPosition::TopCenter => {
                let max_w = (self.canvas_width - pill.right() - gap - 10.0).max(40.0);
                let w = width.min(max_w);
                RectF::new(pill.right() + gap, y, w, h)
            }
        }
    }

    /// Inner content rect below the top icon navigation bar.
    pub fn content_area(&self, panel: RectF) -> RectF {
        let m = self.outer_margin;
        let top = panel.y + m + 38.0;
        RectF::new(
            panel.x + m,
            top,
            panel.width - m * 2.0,
            (panel.bottom() - m - top).max(1.0),
        )
    }

    /// Compact 8-icon pill bar on the left + Pin / Glass / Collapse icons on the right.
    pub fn tab_bar(&self, panel: RectF) -> TabBarLayout {
        let m = self.outer_margin;
        let y = panel.y + m;
        let h = 30.0;
        let pad = 3.0;
        let tab_w = 32.0;
        let gap = 2.0;
        let track_w = pad * 2.0 + 8.0 * tab_w + 7.0 * gap;
        let track = RectF::new(panel.x + m, y, track_w, h);

        let mut tabs = [RectF::default(); 8];
        for (i, slot) in tabs.iter_mut().enumerate() {
            *slot = RectF::new(
                track.x + pad + i as f32 * (tab_w + gap),
                track.y + pad,
                tab_w,
                h - pad * 2.0,
            );
        }

        let action_size = 28.0;
        let action_y = y + (h - action_size) * 0.5;
        let action_gap = 6.0;
        let collapse_btn = RectF::new(
            panel.right() - m - action_size,
            action_y,
            action_size,
            action_size,
        );
        let glass_btn = RectF::new(
            collapse_btn.x - action_gap - action_size,
            action_y,
            action_size,
            action_size,
        );
        let pin_btn = RectF::new(
            glass_btn.x - action_gap - action_size,
            action_y,
            action_size,
            action_size,
        );
        let settings_btn = RectF::new(
            pin_btn.x - action_gap - action_size,
            action_y,
            action_size,
            action_size,
        );

        TabBarLayout {
            track,
            tabs,
            settings_btn,
            pin_btn,
            glass_btn,
            collapse_btn,
        }
    }

    pub fn media_layout(&self, panel: RectF) -> MediaLayout {
        let c = self.content_area(panel);
        let art_size = 78.0;
        let artwork = RectF::new(c.x, c.y + 4.0, art_size, art_size);
        let scrubber = RectF::new(c.x + 42.0, c.y + 104.0, c.width - 84.0, 20.0);

        let row_y = c.bottom() - 44.0;
        let play_size = 42.0;
        let nav_size = 30.0;
        let back_10_btn = RectF::new(c.x, row_y + 6.0, 32.0, nav_size);
        let prev_btn = RectF::new(back_10_btn.right() + 6.0, row_y + 6.0, nav_size, nav_size);
        let play_btn = RectF::new(prev_btn.right() + 10.0, row_y, play_size, play_size);
        let next_btn = RectF::new(play_btn.right() + 10.0, row_y + 6.0, nav_size, nav_size);
        let fwd_10_btn = RectF::new(next_btn.right() + 6.0, row_y + 6.0, 32.0, nav_size);

        let vol_slider_w = 108.0;
        let vol_slider = RectF::new(c.right() - vol_slider_w, row_y + 11.0, vol_slider_w, 20.0);
        let vol_mute_btn = RectF::new(vol_slider.x - 28.0, row_y + 7.0, 26.0, 28.0);

        MediaLayout {
            artwork,
            scrubber,
            back_10_btn,
            prev_btn,
            play_btn,
            next_btn,
            fwd_10_btn,
            vol_mute_btn,
            vol_slider,
        }
    }

    pub fn system_layout(&self, panel: RectF) -> SystemLayout {
        let c = self.content_area(panel);
        let gap = 8.0;
        let cols = 3usize;
        let rows = 2usize;
        let card_w = (c.width - gap * (cols as f32 - 1.0)) / cols as f32;
        let card_h = (c.height - 2.0 - gap * (rows as f32 - 1.0)) / rows as f32;
        let mut cards = [RectF::default(); 6];
        for r in 0..rows {
            for col in 0..cols {
                cards[r * cols + col] = RectF::new(
                    c.x + col as f32 * (card_w + gap),
                    c.y + 2.0 + r as f32 * (card_h + gap),
                    card_w,
                    card_h,
                );
            }
        }
        SystemLayout { cards }
    }

    pub fn controls_layout(&self, panel: RectF) -> ControlsLayout {
        let c = self.content_area(panel);
        let icon_w = 28.0;
        let pct_w = 38.0;
        let mixer_w = 26.0;
        let row_h = 26.0;

        let volume_mute_btn = RectF::new(c.x, c.y + 2.0, icon_w, row_h);
        let mixer_btn = RectF::new(c.right() - mixer_w, c.y + 2.0, mixer_w, row_h);
        let volume_slider = RectF::new(
            volume_mute_btn.right() + 8.0,
            c.y + 2.0,
            c.width - icon_w - pct_w - mixer_w - 22.0,
            row_h,
        );

        let brightness_icon_rect = RectF::new(c.x, c.y + 34.0, icon_w, row_h);
        let brightness_slider = RectF::new(
            brightness_icon_rect.right() + 8.0,
            c.y + 34.0,
            c.width - icon_w - pct_w - 16.0,
            row_h,
        );

        let grid_top = c.y + 70.0;
        let gap = 8.0;
        let cols = 4usize;
        let rows = 2usize;
        let tile_w = (c.width - gap * (cols as f32 - 1.0)) / cols as f32;
        let tile_h = ((c.bottom() - grid_top) - gap * (rows as f32 - 1.0)) / rows as f32;
        let mut tiles = [RectF::default(); 8];
        for r in 0..rows {
            for col in 0..cols {
                tiles[r * cols + col] = RectF::new(
                    c.x + col as f32 * (tile_w + gap),
                    grid_top + r as f32 * (tile_h + gap),
                    tile_w,
                    tile_h,
                );
            }
        }

        // Right-edge chevron button inside the Wi-Fi & Bluetooth tiles to open full pickers.
        let chev_w = 26.0;
        let wifi_picker_btn = RectF::new(
            tiles[0].right() - chev_w,
            tiles[0].y,
            chev_w,
            tiles[0].height,
        );
        let bt_picker_btn = RectF::new(
            tiles[1].right() - chev_w,
            tiles[1].y,
            chev_w,
            tiles[1].height,
        );

        ControlsLayout {
            volume_mute_btn,
            volume_slider,
            mixer_btn,
            brightness_icon_rect,
            brightness_slider,
            tiles,
            wifi_picker_btn,
            bt_picker_btn,
        }
    }

    pub fn sub_list_layout(&self, panel: RectF, has_output_chips: bool) -> SubListLayout {
        let c = self.content_area(panel);
        let back_btn = RectF::new(c.x, c.y, 76.0, 24.0);
        let action_btn = RectF::new(c.right() - 88.0, c.y, 88.0, 24.0);

        let chip_y = c.y + 30.0;
        let chip_gap = 6.0;
        let chip_w = (c.width - chip_gap * 2.0) / 3.0;
        let output_chips = [
            RectF::new(c.x, chip_y, chip_w, 26.0),
            RectF::new(c.x + chip_w + chip_gap, chip_y, chip_w, 26.0),
            RectF::new(c.x + (chip_w + chip_gap) * 2.0, chip_y, chip_w, 26.0),
        ];

        let list_top = if has_output_chips {
            chip_y + 34.0
        } else {
            c.y + 32.0
        };
        let row_count = if has_output_chips { 4 } else { 5 };
        let gap = 5.0;
        let row_h = ((c.bottom() - list_top) - gap * (row_count as f32 - 1.0)) / row_count as f32;
        let mut rows = [RectF::default(); 5];
        let mut row_sliders = [RectF::default(); 5];
        let mut row_mutes = [RectF::default(); 5];
        for i in 0..row_count {
            let r = RectF::new(c.x, list_top + i as f32 * (row_h + gap), c.width, row_h);
            rows[i] = r;
            row_mutes[i] = RectF::new(r.x + 128.0, r.y + (r.height - 22.0) * 0.5, 22.0, 22.0);
            row_sliders[i] = RectF::new(
                row_mutes[i].right() + 6.0,
                r.y + (r.height - 20.0) * 0.5,
                (r.right() - 46.0 - (row_mutes[i].right() + 6.0)).max(60.0),
                20.0,
            );
        }

        SubListLayout {
            back_btn,
            action_btn,
            rows,
            row_sliders,
            row_mutes,
            output_chips,
        }
    }

    pub fn focus_layout(&self, panel: RectF) -> FocusLayout {
        let c = self.content_area(panel);
        let ring_size = 136.0;
        let ring_rect = RectF::new(
            c.x + 12.0,
            c.y + (c.height - ring_size) * 0.5,
            ring_size,
            ring_size,
        );

        let right_x = ring_rect.right() + 26.0;
        let right_w = (c.right() - right_x).max(160.0);

        let mode_track = RectF::new(right_x, c.y + 24.0, right_w, 30.0);
        let pad = 2.0;
        let seg_w = (mode_track.width - pad * 2.0) / 3.0;
        let mode_tabs = [
            RectF::new(
                mode_track.x + pad,
                mode_track.y + pad,
                seg_w,
                mode_track.height - pad * 2.0,
            ),
            RectF::new(
                mode_track.x + pad + seg_w,
                mode_track.y + pad,
                seg_w,
                mode_track.height - pad * 2.0,
            ),
            RectF::new(
                mode_track.x + pad + seg_w * 2.0,
                mode_track.y + pad,
                seg_w,
                mode_track.height - pad * 2.0,
            ),
        ];

        let btn_y = mode_track.bottom() + 18.0;
        let btn_h = 34.0;
        let start_pause_btn = RectF::new(right_x, btn_y, 96.0, btn_h);
        let reset_btn = RectF::new(start_pause_btn.right() + 8.0, btn_y, 68.0, btn_h);
        let minus_btn = RectF::new(reset_btn.right() + 10.0, btn_y, 32.0, btn_h);
        let plus_btn = RectF::new(minus_btn.right() + 6.0, btn_y, 32.0, btn_h);

        FocusLayout {
            ring_rect,
            mode_track,
            mode_tabs,
            start_pause_btn,
            reset_btn,
            minus_btn,
            plus_btn,
        }
    }

    pub fn calendar_layout(&self, panel: RectF) -> CalendarLayout {
        let c = self.content_area(panel);
        let left_w = 172.0;
        let left_pane = RectF::new(c.x, c.y + 4.0, left_w, c.height - 4.0);
        let grid_pane = RectF::new(
            left_pane.right() + 14.0,
            c.y + 4.0,
            c.width - left_w - 14.0,
            c.height - 4.0,
        );

        let nav_size = 24.0;
        let next_month_btn = RectF::new(
            grid_pane.right() - nav_size,
            grid_pane.y,
            nav_size,
            nav_size,
        );
        let prev_month_btn = RectF::new(
            next_month_btn.x - 6.0 - nav_size,
            grid_pane.y,
            nav_size,
            nav_size,
        );
        let add_event_btn = RectF::new(
            left_pane.x,
            left_pane.bottom() - 28.0,
            left_pane.width,
            26.0,
        );

        let cells_top = grid_pane.y + 44.0;
        let cell_w = grid_pane.width / 7.0;
        let cell_h = ((grid_pane.bottom() - cells_top) / 6.0).max(20.0);
        let mut day_cells = [RectF::default(); 42];
        for r in 0..6 {
            for col in 0..7 {
                day_cells[r * 7 + col] = RectF::new(
                    grid_pane.x + col as f32 * cell_w,
                    cells_top + r as f32 * cell_h,
                    cell_w,
                    cell_h,
                );
            }
        }

        CalendarLayout {
            left_pane,
            grid_pane,
            prev_month_btn,
            next_month_btn,
            add_event_btn,
            day_cells,
        }
    }

    pub fn notes_layout(&self, panel: RectF) -> NotesLayout {
        let c = self.content_area(panel);
        let clear_done_btn = RectF::new(c.right() - 74.0, c.y, 74.0, 24.0);
        let add_from_clip_btn = RectF::new(clear_done_btn.x - 86.0, c.y, 80.0, 24.0);
        let list_top = c.y + 30.0;
        let gap = 5.0;
        let row_h = ((c.bottom() - list_top) - gap * 4.0) / 5.0;
        let mut rows = [RectF::default(); 5];
        let mut delete_btns = [RectF::default(); 5];
        for i in 0..5 {
            let r = RectF::new(c.x, list_top + i as f32 * (row_h + gap), c.width, row_h);
            rows[i] = r;
            delete_btns[i] =
                RectF::new(r.right() - 26.0, r.y + (r.height - 22.0) * 0.5, 22.0, 22.0);
        }
        NotesLayout {
            add_from_clip_btn,
            clear_done_btn,
            rows,
            delete_btns,
        }
    }

    pub fn clipboard_layout(&self, panel: RectF) -> ClipboardLayout {
        let c = self.content_area(panel);
        let clear_btn = RectF::new(c.right() - 62.0, c.y, 62.0, 24.0);
        let list_top = c.y + 30.0;
        let gap = 5.0;
        let row_h = ((c.bottom() - list_top) - gap * 4.0) / 5.0;
        let mut rows = [RectF::default(); 5];
        for (i, slot) in rows.iter_mut().enumerate() {
            *slot = RectF::new(c.x, list_top + i as f32 * (row_h + gap), c.width, row_h);
        }
        ClipboardLayout { clear_btn, rows }
    }

    pub fn shelf_layout(&self, panel: RectF) -> ShelfLayout {
        let c = self.content_area(panel);
        let clear_btn = RectF::new(c.right() - 62.0, c.y, 62.0, 24.0);
        let drop_zone = RectF::new(c.x, c.y + 30.0, c.width, c.height - 30.0);
        let gap = 6.0;
        let row_h = ((drop_zone.height - gap * 3.0) / 4.0).max(28.0);
        let mut rows = [RectF::default(); 4];
        let mut remove_btns = [RectF::default(); 4];
        for i in 0..4 {
            let r = RectF::new(
                drop_zone.x,
                drop_zone.y + i as f32 * (row_h + gap),
                drop_zone.width,
                row_h,
            );
            rows[i] = r;
            remove_btns[i] =
                RectF::new(r.right() - 28.0, r.y + (r.height - 24.0) * 0.5, 24.0, 24.0);
        }
        ShelfLayout {
            drop_zone,
            clear_btn,
            rows,
            remove_btns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_pill_and_expanded_card_are_centered_and_snug() {
        let m = NotchMetrics::default();
        let clock = m.target_rect(NotchState::Collapsed, CollapsedMode::Clock, false);
        let media = m.target_rect(NotchState::Collapsed, CollapsedMode::Media, false);
        let expanded = m.target_rect(NotchState::Expanded, CollapsedMode::Clock, false);
        let bubble = m.side_bubble_rect(media, 120.0);

        assert!((clock.center_x() - m.canvas_width * 0.5).abs() < 1e-4);
        assert!((media.center_x() - m.canvas_width * 0.5).abs() < 1e-4);
        assert!((expanded.center_x() - m.canvas_width * 0.5).abs() < 1e-4);
        assert!(bubble.right() < m.canvas_width);
        assert!((190.0..=220.0).contains(&clock.width));
        assert!(expanded.bottom() < m.canvas_height - 20.0);
    }

    #[test]
    fn all_eight_tab_layouts_fit_inside_expanded_panel() {
        let m = NotchMetrics::default();
        let panel = m.target_rect(NotchState::Expanded, CollapsedMode::Clock, false);
        let tb = m.tab_bar(panel);
        for t in tb.tabs {
            assert!(panel.contains(t.center_x(), t.center_y()));
        }
        assert!(tb.track.right() < tb.settings_btn.x);
        assert!(tb.settings_btn.right() < tb.pin_btn.x);

        let cl = m.controls_layout(panel);
        assert!(cl.volume_slider.right() < cl.mixer_btn.x);
        assert!(panel.contains(cl.wifi_picker_btn.center_x(), cl.wifi_picker_btn.center_y()));

        let sub = m.sub_list_layout(panel, true);
        for chip in sub.output_chips {
            assert!(panel.contains(chip.center_x(), chip.center_y()));
        }

        let nl = m.notes_layout(panel);
        for row in nl.rows {
            assert!(panel.contains(row.center_x(), row.center_y()));
        }
    }

    #[test]
    fn corner_positions_align_and_flip_side_bubble() {
        let m = NotchMetrics::default();

        let left_pill = m.target_rect_positioned(
            NotchState::Collapsed,
            CollapsedMode::Clock,
            false,
            NotchShape::Capsule,
            NotchPosition::TopLeft,
            1.0,
        );
        let left_notch = m.target_rect_positioned(
            NotchState::Collapsed,
            CollapsedMode::Clock,
            false,
            NotchShape::Notch,
            NotchPosition::TopLeft,
            1.0,
        );
        let left_bubble = m.side_bubble_rect_positioned(left_pill, 120.0, NotchPosition::TopLeft);
        assert!(left_pill.x >= 8.0 && left_pill.x <= 24.0);
        assert!((left_notch.x - 0.0).abs() < 1e-4);
        assert!(left_bubble.x > left_pill.right());
        assert!(left_bubble.right() < m.canvas_width);

        let right_pill = m.target_rect_positioned(
            NotchState::Collapsed,
            CollapsedMode::Clock,
            false,
            NotchShape::Capsule,
            NotchPosition::TopRight,
            1.0,
        );
        let right_notch = m.target_rect_positioned(
            NotchState::Collapsed,
            CollapsedMode::Clock,
            false,
            NotchShape::Notch,
            NotchPosition::TopRight,
            1.0,
        );
        let right_bubble =
            m.side_bubble_rect_positioned(right_pill, 120.0, NotchPosition::TopRight);
        assert!(right_pill.right() <= m.canvas_width - 8.0);
        assert!((right_notch.right() - m.canvas_width).abs() < 1e-4);
        assert!(right_bubble.right() < right_pill.x);
        assert!(right_bubble.x >= 0.0);
    }
}
