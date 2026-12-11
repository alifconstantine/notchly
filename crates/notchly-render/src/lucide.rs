//! Native HiDPI Lucide SVG icon rasterizer (`resvg` + `tiny-skia`) with per-(icon, size, color) caching.
//!
//! Icon geometries follow the open-source Lucide icon specification (ISC License, 24×24 viewBox,
//! round linecaps & linejoins) so every icon in Notchly renders identically to `lucide-react`.

use std::collections::HashMap;

use notchly_core::Rgba8;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

/// Curated set of Lucide icons used across Notchly's Dynamic Island surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LucideIcon {
    // 7 Top Navigation Tabs
    Music,
    Cpu,
    SlidersHorizontal,
    Timer,
    Calendar,
    StickyNote,
    ClipboardList,
    Inbox,
    // Top Right Actions
    Settings,
    Pin,
    Sparkles,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    Close,
    // Media Transport & Audio
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Volume2,
    VolumeX,
    Headphones,
    // Controls, Hardware & Side Bubble
    Sun,
    Wifi,
    Lock,
    Check,
    Plus,
    RefreshCw,
    Bluetooth,
    Moon,
    Coffee,
    Mic,
    MicOff,
    Video,
    Download,
    Bell,
    Eye,
    // System Telemetry Cards
    MemoryStick,
    Battery,
    BatteryCharging,
    ArrowUpDown,
    HardDrive,
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    icon: LucideIcon,
    size_px: u32,
    color: Rgba8,
    stroke_x10: u8,
}

/// Cached premultiplied RGBA8 bitmap produced by `resvg` + `tiny-skia`.
pub struct CachedIcon {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8 pixels from `tiny-skia`.
    pub premul_rgba: Vec<u8>,
}

/// Fast SVG-to-pixmap cache for authentic Lucide icons at any HiDPI size & tint color.
#[derive(Default)]
pub struct LucideCache {
    entries: HashMap<CacheKey, CachedIcon>,
}

impl LucideCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a cached premultiplied RGBA8 bitmap for `icon` at `size_px × size_px` tinted with `color`.
    pub fn get_or_render(
        &mut self,
        icon: LucideIcon,
        size_px: u32,
        color: Rgba8,
        stroke_width: f32,
    ) -> Option<&CachedIcon> {
        let size_px = size_px.clamp(8, 128);
        let stroke_x10 = (stroke_width * 10.0).round().clamp(10.0, 35.0) as u8;
        let key = CacheKey {
            icon,
            size_px,
            color,
            stroke_x10,
        };
        if let std::collections::hash_map::Entry::Vacant(e) = self.entries.entry(key) {
            let rendered = rasterize_lucide(icon, size_px, color, stroke_x10 as f32 / 10.0)?;
            e.insert(rendered);
        }
        self.entries.get(&key)
    }
}

fn rasterize_lucide(
    icon: LucideIcon,
    size_px: u32,
    color: Rgba8,
    stroke_width: f32,
) -> Option<CachedIcon> {
    let hex = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
    let opacity = (color.a as f32 / 255.0).clamp(0.0, 1.0);
    let body = icon_svg_body(icon, &hex);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="{hex}" stroke-opacity="{opacity:.3}" fill-opacity="{opacity:.3}" stroke-width="{stroke_width:.2}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"##
    );

    let opts = Options::default();
    let tree = Tree::from_str(&svg, &opts).ok()?;
    let mut pixmap = Pixmap::new(size_px, size_px)?;
    let scale = size_px as f32 / 24.0;
    let transform = Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    Some(CachedIcon {
        width: size_px,
        height: size_px,
        premul_rgba: pixmap.take(),
    })
}

fn icon_svg_body(icon: LucideIcon, hex: &str) -> String {
    match icon {
        LucideIcon::Music => {
            r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#
                .to_string()
        }
        LucideIcon::Cpu => {
            r#"<rect width="16" height="16" x="4" y="4" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M15 2v2"/><path d="M15 20v2"/><path d="M2 15h2"/><path d="M2 9h2"/><path d="M20 15h2"/><path d="M20 9h2"/><path d="M9 2v2"/><path d="M9 20v2"/>"#
                .to_string()
        }
        LucideIcon::SlidersHorizontal => {
            r#"<line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/>"#
                .to_string()
        }
        LucideIcon::Timer => {
            r#"<line x1="10" x2="14" y1="2" y2="2"/><line x1="12" x2="15" y1="14" y2="11"/><circle cx="12" cy="14" r="8"/>"#
                .to_string()
        }
        LucideIcon::Calendar => {
            r#"<path d="M8 2v4"/><path d="M16 2v4"/><rect width="18" height="18" x="3" y="4" rx="2"/><path d="M3 10h18"/>"#
                .to_string()
        }
        LucideIcon::StickyNote => {
            r#"<path d="M16 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8Z"/><path d="M15 3v4a2 2 0 0 0 2 2h4"/>"#
                .to_string()
        }
        LucideIcon::ClipboardList => {
            r#"<rect width="8" height="4" x="8" y="2" rx="1" ry="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="M12 11h4"/><path d="M12 16h4"/><path d="M8 11h.01"/><path d="M8 16h.01"/>"#
                .to_string()
        }
        LucideIcon::Inbox => {
            r#"<polyline points="22 12 16 12 14 15 10 15 8 12 2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>"#
                .to_string()
        }
        LucideIcon::Settings => {
            r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#
                .to_string()
        }
        LucideIcon::Pin => {
            r#"<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>"#
                .to_string()
        }
        LucideIcon::Sparkles => {
            r#"<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/>"#
                .to_string()
        }
        LucideIcon::ChevronUp => r#"<path d="m18 15-6-6-6 6"/>"#.to_string(),
        LucideIcon::ChevronLeft => r#"<path d="m15 18-6-6 6-6"/>"#.to_string(),
        LucideIcon::ChevronRight => r#"<path d="m9 18 6-6-6-6"/>"#.to_string(),
        LucideIcon::Close => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#.to_string(),
        LucideIcon::Play => format!(r#"<polygon points="6 3 20 12 6 21 6 3" fill="{hex}"/>"#),
        LucideIcon::Pause => format!(
            r#"<rect x="6" y="4" width="4" height="16" rx="1" fill="{hex}"/><rect x="14" y="4" width="4" height="16" rx="1" fill="{hex}"/>"#
        ),
        LucideIcon::SkipBack => {
            r#"<polygon points="19 20 9 12 19 4 19 20"/><line x1="5" x2="5" y1="19" y2="5"/>"#
                .to_string()
        }
        LucideIcon::SkipForward => {
            r#"<polygon points="5 4 15 12 5 20 5 4"/><line x1="19" x2="19" y1="5" y2="19"/>"#
                .to_string()
        }
        LucideIcon::Volume2 => {
            r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/>"#
                .to_string()
        }
        LucideIcon::VolumeX => {
            r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><line x1="22" x2="16" y1="9" y2="15"/><line x1="16" x2="22" y1="9" y2="15"/>"#
                .to_string()
        }
        LucideIcon::Headphones => {
            r#"<path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"/>"#
                .to_string()
        }
        LucideIcon::Lock => {
            r#"<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>"#
                .to_string()
        }
        LucideIcon::Check => r#"<path d="M20 6 9 17l-5-5"/>"#.to_string(),
        LucideIcon::Plus => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#.to_string(),
        LucideIcon::RefreshCw => {
            r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#
                .to_string()
        }
        LucideIcon::Video => {
            r#"<path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5"/><rect x="2" y="6" width="14" height="12" rx="2"/>"#
                .to_string()
        }
        LucideIcon::Download => {
            r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>"#
                .to_string()
        }
        LucideIcon::Bell => {
            r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>"#
                .to_string()
        }
        LucideIcon::Sun => {
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#
                .to_string()
        }
        LucideIcon::Wifi => {
            r#"<path d="M12 20h.01"/><path d="M2 8.82a15 15 0 0 1 20 0"/><path d="M5 12.859a10 10 0 0 1 14 0"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/>"#
                .to_string()
        }
        LucideIcon::Bluetooth => r#"<path d="m7 7 10 10-5 5V2l5 5L7 17"/>"#.to_string(),
        LucideIcon::Moon => r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>"#.to_string(),
        LucideIcon::Coffee => {
            r#"<path d="M10 2v2"/><path d="M14 2v2"/><path d="M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h14a4 4 0 1 1 0 8h-1"/><path d="M6 2v2"/>"#
                .to_string()
        }
        LucideIcon::Mic => {
            r#"<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>"#
                .to_string()
        }
        LucideIcon::MicOff => {
            r#"<line x1="2" x2="22" y1="2" y2="22"/><path d="M18.89 13.23A7.12 7.12 0 0 0 19 12v-2"/><path d="M5 10v2a7 7 0 0 0 12 5"/><path d="M15 9.34V5a3 3 0 0 0-5.68-1.33"/><path d="M9 9v3a3 3 0 0 0 5.12 2.12"/><line x1="12" x2="12" y1="19" y2="22"/>"#
                .to_string()
        }
        LucideIcon::Eye => {
            r#"<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>"#
                .to_string()
        }
        LucideIcon::MemoryStick => {
            r#"<path d="M6 19v-3"/><path d="M10 19v-3"/><path d="M14 19v-3"/><path d="M18 19v-3"/><path d="M8 11V9"/><path d="M16 11V9"/><path d="M12 11V9"/><path d="M2 15h20"/><path d="M2 7a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v1.1a2 2 0 0 0 0 3.837V17a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-5.1a2 2 0 0 0 0-3.837Z"/>"#
                .to_string()
        }
        LucideIcon::Battery => {
            r#"<rect width="16" height="10" x="2" y="7" rx="2" ry="2"/><line x1="22" x2="22" y1="11" y2="13"/>"#
                .to_string()
        }
        LucideIcon::BatteryCharging => {
            r#"<path d="M15 7h1a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-2"/><path d="M6 7H4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h1"/><path d="m11 7-3 5h4l-3 5"/><line x1="22" x2="22" y1="11" y2="13"/>"#
                .to_string()
        }
        LucideIcon::ArrowUpDown => {
            r#"<path d="m21 16-4 4-4-4"/><path d="M17 20V4"/><path d="m3 8 4-4 4 4"/><path d="M7 4v16"/>"#
                .to_string()
        }
        LucideIcon::HardDrive => {
            r#"<line x1="22" x2="2" y1="12" y2="12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" x2="6.01" y1="16" y2="16"/><line x1="10" x2="10.01" y1="16" y2="16"/>"#
                .to_string()
        }
        LucideIcon::Clock => {
            r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_lucide_icons_cleanly_with_visible_pixels() {
        let all = [
            LucideIcon::Music,
            LucideIcon::Cpu,
            LucideIcon::SlidersHorizontal,
            LucideIcon::Timer,
            LucideIcon::Calendar,
            LucideIcon::StickyNote,
            LucideIcon::ClipboardList,
            LucideIcon::Inbox,
            LucideIcon::Settings,
            LucideIcon::Pin,
            LucideIcon::Sparkles,
            LucideIcon::ChevronUp,
            LucideIcon::ChevronLeft,
            LucideIcon::ChevronRight,
            LucideIcon::Close,
            LucideIcon::Play,
            LucideIcon::Pause,
            LucideIcon::SkipBack,
            LucideIcon::SkipForward,
            LucideIcon::Volume2,
            LucideIcon::VolumeX,
            LucideIcon::Headphones,
            LucideIcon::Sun,
            LucideIcon::Wifi,
            LucideIcon::Lock,
            LucideIcon::Check,
            LucideIcon::Plus,
            LucideIcon::RefreshCw,
            LucideIcon::Bluetooth,
            LucideIcon::Moon,
            LucideIcon::Coffee,
            LucideIcon::Mic,
            LucideIcon::MicOff,
            LucideIcon::Video,
            LucideIcon::Download,
            LucideIcon::Bell,
            LucideIcon::Eye,
            LucideIcon::MemoryStick,
            LucideIcon::Battery,
            LucideIcon::BatteryCharging,
            LucideIcon::ArrowUpDown,
            LucideIcon::HardDrive,
            LucideIcon::Clock,
        ];
        let mut cache = LucideCache::new();
        for icon in all {
            let bmp = cache
                .get_or_render(icon, 20, Rgba8::new(255, 255, 255, 240), 1.9)
                .unwrap_or_else(|| panic!("Lucide icon {icon:?} failed to render"));
            assert_eq!(bmp.width, 20);
            assert_eq!(bmp.height, 20);
            assert!(
                bmp.premul_rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|px| px[3] > 20),
                "Lucide icon {icon:?} produced blank pixmap"
            );
        }
    }
}
