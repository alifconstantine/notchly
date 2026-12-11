//! Core pure-Rust domain models for Notchly: Apple HIG layout metrics, multi-shape geometry,
//! persistent atomic JSON config, `.ics` calendar parser, adaptive WCAG ink palettes, and service snapshots.

pub mod clock;
pub mod config;
pub mod contrast;
pub mod ipc;
pub mod notch;
pub mod state;

pub use clock::{ClockSnapshot, Locale};
pub use config::{CalendarEvent, GlassMaterialConfig, NotchConfig, QuickNote, parse_ics_events};
pub use contrast::{DEFAULT_ACCENT, InkPalette, Rgba8, relative_luminance};
pub use ipc::{
    DiagnosticsSnapshot, SETTINGS_PIPE_NAME, SettingsAction, SettingsRequest, SettingsResponse,
    SettingsSnapshot,
};
pub use notch::{
    CalendarLayout, ClipboardLayout, CollapsedMode, ControlsLayout, FocusLayout, GlassPreset,
    MediaLayout, NotchMetrics, NotchPosition, NotchShape, NotchState, NotchTab, NotesLayout, RectF,
    ShelfLayout, SubListLayout, SystemLayout, TabBarLayout,
};
pub use state::{
    AppAudioSession, ArtworkImage, AudioOutputDevice, BatterySnapshot, BluetoothDevice,
    CalendarCell, CalendarState, ClipboardEntry, ClipboardSnapshot, ControlsSnapshot,
    ControlsSubView, FocusMode, FocusSnapshot, MediaSnapshot, PrivacyState, SPARKLINE_LEN,
    ShelfItem, ShelfSnapshot, SideBubbleKind, SystemSnapshot, ToastKind, WifiNetwork,
};
