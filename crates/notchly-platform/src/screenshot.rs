//! Clean-room "Screenshot with Notchly" capture helper.
//!
//! Captures the primary monitor (including DirectComposition transparent overlays like Notchly
//! once `WDA_EXCLUDEFROMCAPTURE` is momentarily released), saves a timestamped PNG under
//! `%USERPROFILE%\Pictures\Screenshots\`, and copies the bitmap directly to the Windows clipboard
//! (`CF_DIB`) so the user can paste immediately with `Ctrl+V`.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;

use tracing::info;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

use crate::wallpaper::MonitorInfo;

const CF_DIB: u32 = 8;

/// Captures the primary monitor including layered/DirectComposition overlays, saves a PNG to
/// `%USERPROFILE%\Pictures\Screenshots\`, and places a `CF_DIB` copy on the Windows clipboard.
pub fn capture_primary_monitor_with_overlay(monitor: MonitorInfo) -> Result<PathBuf, String> {
    let w = monitor.width.max(1);
    let h = monitor.height.max(1);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // Top-down BGRA
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let bgra = unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("GetDC(None) failed".to_string());
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return Err("CreateCompatibleDC failed".to_string());
        }

        let mut bits: *mut c_void = ptr::null_mut();
        let hbmp = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                format!("CreateDIBSection failed: {e}")
            })?;

        let old = SelectObject(mem_dc, hbmp.into());
        let blit_res = BitBlt(
            mem_dc,
            0,
            0,
            w as i32,
            h as i32,
            Some(screen_dc),
            monitor.left,
            monitor.top,
            SRCCOPY | CAPTUREBLT,
        );

        let pixel_bytes = if blit_res.is_ok() && !bits.is_null() {
            let slice = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
            Ok(slice.to_vec())
        } else {
            Err("BitBlt(SRCCOPY | CAPTUREBLT) failed".to_string())
        };

        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        pixel_bytes?
    };

    // Copy to Windows clipboard as bottom-up 32-bit CF_DIB (best effort).
    let _ = copy_bgra_to_clipboard(w, h, &bgra);

    // Convert BGRA -> opaque RGBA PNG.
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| "Failed to construct screenshot image".to_string())?;

    let out_dir = screenshots_dir();
    let _ = std::fs::create_dir_all(&out_dir);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out_path = out_dir.join(format!("Notchly_{ts}.png"));
    img.save(&out_path)
        .map_err(|e| format!("Failed to save screenshot PNG: {e}"))?;

    info!(path = %out_path.display(), width = w, height = h, "Saved Screenshot with Notchly");
    Ok(out_path)
}

fn screenshots_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        PathBuf::from(profile).join("Pictures").join("Screenshots")
    } else {
        std::env::temp_dir()
    }
}

fn copy_bgra_to_clipboard(w: u32, h: u32, top_down_bgra: &[u8]) -> bool {
    let header_size = size_of::<BITMAPINFOHEADER>();
    let row_bytes = (w as usize) * 4;
    let total_size = header_size + row_bytes * (h as usize);

    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();

        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, total_size) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return false;
        }

        let header = BITMAPINFOHEADER {
            biSize: header_size as u32,
            biWidth: w as i32,
            biHeight: h as i32, // Bottom-up DIB for maximum Windows app compatibility
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: (row_bytes * h as usize) as u32,
            ..Default::default()
        };
        ptr::copy_nonoverlapping(
            (&raw const header).cast::<u8>(),
            ptr.cast::<u8>(),
            header_size,
        );

        let dst_pixels = ptr.cast::<u8>().add(header_size);
        for y in 0..h as usize {
            let src_row = &top_down_bgra[(h as usize - 1 - y) * row_bytes..][..row_bytes];
            ptr::copy_nonoverlapping(src_row.as_ptr(), dst_pixels.add(y * row_bytes), row_bytes);
        }

        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_DIB, Some(HANDLE(hmem.0))).is_ok();
        if !ok {
            let _ = GlobalFree(Some(hmem));
        }
        let _ = CloseClipboard();
        ok
    }
}
