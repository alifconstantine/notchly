//! Reads the current Windows 11 desktop wallpaper via `IDesktopWallpaper` and crops the exact
//! screen region behind an overlay window (supporting Fill, Fit, Stretch, Center, Tile, Span).

use std::path::PathBuf;

use image::{DynamicImage, GenericImageView, Rgba, RgbaImage, imageops::FilterType};
use notchly_core::relative_luminance;
use tracing::{info, warn};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

/// Physical bounds and effective DPI scale of a Windows monitor.
#[derive(Clone, Copy, Debug)]
pub struct MonitorInfo {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl MonitorInfo {
    /// Queries the primary Windows 11 monitor's physical bounds and effective DPI scale factor.
    pub fn primary() -> Self {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let ok = GetMonitorInfoW(hmon, &mut info).as_bool();
            let rect = if ok {
                info.rcMonitor
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                }
            };

            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let scale = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
                && dpi_x >= 96
            {
                dpi_x as f32 / 96.0
            } else {
                1.0
            };

            Self {
                left: rect.left,
                top: rect.top,
                width: (rect.right - rect.left).max(1) as u32,
                height: (rect.bottom - rect.top).max(1) as u32,
                scale,
            }
        }
    }
}

/// Windows desktop wallpaper fit mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperPosition {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Span,
}

impl From<DESKTOP_WALLPAPER_POSITION> for WallpaperPosition {
    fn from(pos: DESKTOP_WALLPAPER_POSITION) -> Self {
        match pos {
            DWPOS_CENTER => Self::Center,
            DWPOS_TILE => Self::Tile,
            DWPOS_STRETCH => Self::Stretch,
            DWPOS_FIT => Self::Fit,
            DWPOS_SPAN => Self::Span,
            DWPOS_FILL => Self::Fill,
            _ => Self::Fill,
        }
    }
}

/// Cropped RGBA8 wallpaper texture matching the exact physical pixels behind the overlay window.
pub struct BackdropSample {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Average relative luminance (`0.0..=1.0`) of the pill region for Apple HIG adaptive contrast.
    pub pill_luminance: f32,
    pub source_label: String,
}

struct DesktopWallpaperData {
    path: Option<PathBuf>,
    position: WallpaperPosition,
    bg_rgb: [u8; 3],
}

fn query_desktop_wallpaper(monitor: MonitorInfo) -> DesktopWallpaperData {
    unsafe {
        if let Ok(dw) =
            CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
        {
            let position = dw
                .GetPosition()
                .map(WallpaperPosition::from)
                .unwrap_or(WallpaperPosition::Fill);

            let bg_rgb = dw
                .GetBackgroundColor()
                .map(|c| {
                    let v = c.0;
                    [
                        (v & 0xFF) as u8,
                        ((v >> 8) & 0xFF) as u8,
                        ((v >> 16) & 0xFF) as u8,
                    ]
                })
                .unwrap_or([24, 28, 36]);

            let count = dw.GetMonitorDevicePathCount().unwrap_or(0);
            let mut matched_path: Option<PathBuf> = None;

            for i in 0..count {
                if let Ok(id_pwstr) = dw.GetMonitorDevicePathAt(i) {
                    let is_primary = dw
                        .GetMonitorRECT(id_pwstr)
                        .map(|r| r.left == monitor.left && r.top == monitor.top)
                        .unwrap_or(i == 0);
                    if (is_primary || matched_path.is_none())
                        && let Ok(wp_pwstr) = dw.GetWallpaper(id_pwstr)
                    {
                        let s = wp_pwstr.to_string().unwrap_or_default();
                        if !s.is_empty() {
                            matched_path = Some(PathBuf::from(s));
                            if is_primary {
                                break;
                            }
                        }
                    }
                }
            }

            if matched_path.is_some() {
                return DesktopWallpaperData {
                    path: matched_path,
                    position,
                    bg_rgb,
                };
            }
        }

        // Fallback to SystemParametersInfoW(SPI_GETDESKWALLPAPER)
        let mut buf = [0u16; 1024];
        let ok = SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok();
        let path = if ok {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..end]);
            if s.is_empty() {
                None
            } else {
                Some(PathBuf::from(s))
            }
        } else {
            None
        };

        DesktopWallpaperData {
            path,
            position: WallpaperPosition::Fill,
            bg_rgb: [24, 28, 36],
        }
    }
}

fn transcoded_wallpaper_fallback() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let themes_dir = PathBuf::from(appdata).join("Microsoft\\Windows\\Themes");
    let transcoded = themes_dir.join("TranscodedWallpaper");
    if transcoded.is_file() {
        return Some(transcoded);
    }
    let cached_dir = themes_dir.join("CachedFiles");
    if let Ok(entries) = std::fs::read_dir(cached_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn decode_wallpaper_image(path: Option<PathBuf>) -> Option<(DynamicImage, String)> {
    let candidate_paths: Vec<PathBuf> = path
        .into_iter()
        .chain(transcoded_wallpaper_fallback())
        .collect();

    candidate_paths.into_iter().find_map(|p| {
        if !p.is_file() {
            warn!(path = %p.display(), "Wallpaper path missing on disk; trying fallback");
            return None;
        }
        // Windows `TranscodedWallpaper` has no file extension, so guess format from file bytes.
        match image::ImageReader::open(&p)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| e.to_string())
            .and_then(|r| r.decode().map_err(|e| e.to_string()))
        {
            Ok(img) => Some((img, p.display().to_string())),
            Err(e) => {
                warn!(path = %p.display(), error = %e, "Failed to decode wallpaper image");
                None
            }
        }
    })
}

/// Samples the exact wallpaper region behind `(win_x_in_mon, win_y_in_mon, win_w, win_h)` on `monitor`.
pub fn sample_monitor_backdrop(
    monitor: MonitorInfo,
    win_x_in_mon: i32,
    win_y_in_mon: i32,
    win_w: u32,
    win_h: u32,
) -> BackdropSample {
    let data = query_desktop_wallpaper(monitor);
    let decoded = decode_wallpaper_image(data.path);

    let (cropped, label) = match decoded {
        Some((img, label)) => {
            info!(wallpaper = %label, position = ?data.position, "Loaded Windows wallpaper backdrop");
            let region = crop_wallpaper_region(
                &img,
                monitor.width,
                monitor.height,
                data.position,
                data.bg_rgb,
                win_x_in_mon,
                win_y_in_mon,
                win_w,
                win_h,
            );
            (region, label)
        }
        None => {
            info!(rgb = ?data.bg_rgb, "Using solid desktop background color for backdrop");
            let fallback = synthesize_fallback_backdrop(win_w, win_h, data.bg_rgb);
            (fallback, "Solid Desktop Color".to_string())
        }
    };

    let pill_luminance = estimate_top_center_luminance(&cropped);
    BackdropSample {
        width: win_w,
        height: win_h,
        rgba: cropped.into_raw(),
        pill_luminance,
        source_label: label,
    }
}

#[allow(clippy::too_many_arguments)]
fn crop_wallpaper_region(
    img: &DynamicImage,
    mon_w: u32,
    mon_h: u32,
    position: WallpaperPosition,
    bg_rgb: [u8; 3],
    win_x: i32,
    win_y: i32,
    win_w: u32,
    win_h: u32,
) -> RgbaImage {
    let (img_w, img_h) = img.dimensions();
    let src = img.to_rgba8();
    let bg = Rgba([bg_rgb[0], bg_rgb[1], bg_rgb[2], 255]);

    match position {
        WallpaperPosition::Tile => {
            let mut out = RgbaImage::from_pixel(win_w, win_h, bg);
            for y in 0..win_h {
                let sy = (win_y + y as i32).rem_euclid(img_h as i32) as u32;
                for x in 0..win_w {
                    let sx = (win_x + x as i32).rem_euclid(img_w as i32) as u32;
                    out.put_pixel(x, y, *src.get_pixel(sx, sy));
                }
            }
            out
        }
        WallpaperPosition::Center => {
            let off_x = (mon_w as i32 - img_w as i32) / 2;
            let off_y = (mon_h as i32 - img_h as i32) / 2;
            let mut out = RgbaImage::from_pixel(win_w, win_h, bg);
            for y in 0..win_h {
                let sy = win_y + y as i32 - off_y;
                if sy < 0 || sy >= img_h as i32 {
                    continue;
                }
                for x in 0..win_w {
                    let sx = win_x + x as i32 - off_x;
                    if sx >= 0 && sx < img_w as i32 {
                        out.put_pixel(x, y, *src.get_pixel(sx as u32, sy as u32));
                    }
                }
            }
            out
        }
        WallpaperPosition::Stretch => sample_scaled_region(
            &src,
            mon_w as f32,
            mon_h as f32,
            0.0,
            0.0,
            bg,
            win_x,
            win_y,
            win_w,
            win_h,
        ),
        WallpaperPosition::Fit => {
            let scale = (mon_w as f32 / img_w as f32).min(mon_h as f32 / img_h as f32);
            let draw_w = img_w as f32 * scale;
            let draw_h = img_h as f32 * scale;
            let off_x = (mon_w as f32 - draw_w) * 0.5;
            let off_y = (mon_h as f32 - draw_h) * 0.5;
            sample_scaled_region(
                &src, draw_w, draw_h, off_x, off_y, bg, win_x, win_y, win_w, win_h,
            )
        }
        WallpaperPosition::Fill | WallpaperPosition::Span => {
            let scale = (mon_w as f32 / img_w as f32).max(mon_h as f32 / img_h as f32);
            let draw_w = img_w as f32 * scale;
            let draw_h = img_h as f32 * scale;
            let off_x = (mon_w as f32 - draw_w) * 0.5;
            let off_y = (mon_h as f32 - draw_h) * 0.5;
            sample_scaled_region(
                &src, draw_w, draw_h, off_x, off_y, bg, win_x, win_y, win_w, win_h,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_scaled_region(
    src: &RgbaImage,
    draw_w: f32,
    draw_h: f32,
    off_x: f32,
    off_y: f32,
    bg: Rgba<u8>,
    win_x: i32,
    win_y: i32,
    win_w: u32,
    win_h: u32,
) -> RgbaImage {
    let (img_w, img_h) = src.dimensions();
    // Fast-path: crop the needed source sub-region first, then Lanczos/Triangle resize only that slice!
    let u0 = ((win_x as f32 - off_x) / draw_w).clamp(0.0, 1.0);
    let v0 = ((win_y as f32 - off_y) / draw_h).clamp(0.0, 1.0);
    let u1 = (((win_x + win_w as i32) as f32 - off_x) / draw_w).clamp(0.0, 1.0);
    let v1 = (((win_y + win_h as i32) as f32 - off_y) / draw_h).clamp(0.0, 1.0);

    // If fully covered by the scaled wallpaper (true for Fill/Stretch), crop + resize directly.
    if win_x as f32 >= off_x
        && (win_x + win_w as i32) as f32 <= off_x + draw_w
        && win_y as f32 >= off_y
        && (win_y + win_h as i32) as f32 <= off_y + draw_h
        && u1 > u0
        && v1 > v0
    {
        let sx = (u0 * img_w as f32).floor() as u32;
        let sy = (v0 * img_h as f32).floor() as u32;
        let sx1 = (u1 * img_w as f32).ceil().min(img_w as f32) as u32;
        let sy1 = (v1 * img_h as f32).ceil().min(img_h as f32) as u32;
        let sw = sx1.saturating_sub(sx).max(1);
        let sh = sy1.saturating_sub(sy).max(1);
        let view = image::imageops::crop_imm(src, sx, sy, sw, sh).to_image();
        return image::imageops::resize(&view, win_w, win_h, FilterType::Triangle);
    }

    // Letterboxed (Fit) case: bilinear sample with background fill outside image bounds.
    let mut out = RgbaImage::from_pixel(win_w, win_h, bg);
    for y in 0..win_h {
        let fy = (win_y as f32 + y as f32 - off_y) / draw_h * img_h as f32;
        if fy < 0.0 || fy >= img_h as f32 {
            continue;
        }
        let sy = (fy as u32).min(img_h - 1);
        for x in 0..win_w {
            let fx = (win_x as f32 + x as f32 - off_x) / draw_w * img_w as f32;
            if fx >= 0.0 && fx < img_w as f32 {
                let sx = (fx as u32).min(img_w - 1);
                out.put_pixel(x, y, *src.get_pixel(sx, sy));
            }
        }
    }
    out
}

fn synthesize_fallback_backdrop(w: u32, h: u32, rgb: [u8; 3]) -> RgbaImage {
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        let t = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let u = x as f32 / w.max(1) as f32;
            let lift = (1.0 - t) * 18.0 + ((u - 0.5).abs() * -10.0);
            let r = (rgb[0] as f32 + lift).clamp(0.0, 255.0) as u8;
            let g = (rgb[1] as f32 + lift).clamp(0.0, 255.0) as u8;
            let b = (rgb[2] as f32 + lift + 6.0).clamp(0.0, 255.0) as u8;
            out.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    out
}

fn estimate_top_center_luminance(img: &RgbaImage) -> f32 {
    let (w, h) = img.dimensions();
    let x0 = w / 4;
    let x1 = (w * 3 / 4).max(x0 + 1).min(w);
    let y0 = 0;
    let y1 = (h / 3).max(1).min(h);
    let mut sum = 0.0f64;
    let mut count = 0u64;
    let step = 4usize;
    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let p = img.get_pixel(x, y).0;
            sum += relative_luminance(
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
            ) as f64;
            count += 1;
        }
    }
    if count == 0 {
        0.2
    } else {
        (sum / count as f64) as f32
    }
}

/// Extracted vivid wallpaper palette + compact base64 JPEG preview for the macOS-style Settings preview card.
pub struct WallpaperThemeInfo {
    pub palette: Vec<[u8; 3]>,
    pub preview_data_url: Option<String>,
}

/// Extracts up to 5 distinct vivid accent colours + a small `360×150` JPEG preview from the current wallpaper.
pub fn extract_wallpaper_theme(monitor: MonitorInfo) -> WallpaperThemeInfo {
    let data = query_desktop_wallpaper(monitor);
    let img = decode_wallpaper_image(data.path)
        .map(|(img, _)| img)
        .unwrap_or_else(|| {
            DynamicImage::ImageRgba8(synthesize_fallback_backdrop(360, 150, data.bg_rgb))
        });

    let thumb = img
        .resize_to_fill(360, 150, FilterType::Triangle)
        .to_rgba8();
    let palette = extract_vivid_palette(&thumb, 5);

    let mut jpeg_bytes = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut jpeg_bytes);
    let rgb_thumb = DynamicImage::ImageRgba8(thumb).to_rgb8();
    let preview_data_url = rgb_thumb
        .write_to(&mut cursor, image::ImageFormat::Jpeg)
        .ok()
        .map(|()| format!("data:image/jpeg;base64,{}", encode_base64(&jpeg_bytes)));

    WallpaperThemeInfo {
        palette,
        preview_data_url,
    }
}

fn extract_vivid_palette(img: &RgbaImage, max_colors: usize) -> Vec<[u8; 3]> {
    // 12 hue buckets (30° each) weighted by saturation & pleasant UI lightness.
    let mut buckets = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 12];
    for (i, px) in img.pixels().enumerate() {
        if i % 3 != 0 {
            continue;
        }
        let r = px.0[0] as f32 / 255.0;
        let g = px.0[1] as f32 / 255.0;
        let b = px.0[2] as f32 / 255.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        if delta < 0.14 || max_c < 0.22 {
            continue;
        }
        let sat = delta / max_c.max(1e-4);
        let hue = if (max_c - r).abs() < 1e-5 {
            ((g - b) / delta).rem_euclid(6.0) * 60.0
        } else if (max_c - g).abs() < 1e-5 {
            (((b - r) / delta) + 2.0) * 60.0
        } else {
            (((r - g) / delta) + 4.0) * 60.0
        };
        let idx = ((hue / 30.0) as usize).min(11);
        let w = (sat * sat * (0.4 + 0.6 * max_c)) as f64;
        buckets[idx].0 += px.0[0] as f64 * w;
        buckets[idx].1 += px.0[1] as f64 * w;
        buckets[idx].2 += px.0[2] as f64 * w;
        buckets[idx].3 += w;
    }

    let mut ranked: Vec<(f64, [u8; 3])> = buckets
        .iter()
        .filter(|b| b.3 > 2.0)
        .map(|b| {
            let mut r = (b.0 / b.3).clamp(0.0, 255.0);
            let mut g = (b.1 / b.3).clamp(0.0, 255.0);
            let mut bl = (b.2 / b.3).clamp(0.0, 255.0);
            // Lift overly dark wallpaper accents slightly so they stay crisp on dark Liquid Glass.
            let mx = r.max(g).max(bl);
            if mx > 1.0 && mx < 165.0 {
                let scale = 175.0 / mx;
                r = (r * scale).min(255.0);
                g = (g * scale).min(255.0);
                bl = (bl * scale).min(255.0);
            }
            (b.3, [r.round() as u8, g.round() as u8, bl.round() as u8])
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut out = Vec::new();
    for (_, col) in ranked {
        let too_close = out.iter().any(|existing: &[u8; 3]| {
            let dr = existing[0] as i32 - col[0] as i32;
            let dg = existing[1] as i32 - col[1] as i32;
            let db = existing[2] as i32 - col[2] as i32;
            dr * dr + dg * dg + db * db < 2400
        });
        if !too_close {
            out.push(col);
            if out.len() >= max_colors {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push([10, 132, 255]);
    }
    out
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
