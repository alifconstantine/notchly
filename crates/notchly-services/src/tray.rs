//! Native Windows 11 System Tray icon (`Shell_NotifyIconW`) and Win32 context menu.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_BITFIELDS, BITMAPV5HEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    GetDC, HBITMAP, ReleaseDC,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, ICONINFO, IDI_APPLICATION, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    PostMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_CONTEXTMENU, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
};
use windows::core::{PCWSTR, w};

/// Default custom window message ID (`WM_APP + 1`) used for tray icon notifications.
pub const WM_TRAY_ICON: u32 = 0x8000 + 1;

const TRAY_UID: u32 = 1;
const CMD_OPEN_SETTINGS: usize = 1007;
const CMD_TOGGLE_EXPAND: usize = 1001;
const CMD_TOGGLE_LIVE_GLASS: usize = 1002;
const CMD_TOGGLE_PRESET: usize = 1003;
const CMD_TOGGLE_SHAPE: usize = 1006;
const CMD_SCREENSHOT: usize = 1005;
const CMD_QUIT: usize = 1004;

/// Actions triggered by interacting with the Notchly system tray icon or menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    OpenSettings,
    ToggleExpand,
    ToggleLiveGlass,
    TogglePreset,
    ToggleShape,
    ScreenshotWithNotchly,
    Quit,
}

/// Manages a Windows System Tray icon and its native Win32 popup context menu.
pub struct TrayIcon {
    hwnd: HWND,
    owned_icon: Option<HICON>,
}

impl TrayIcon {
    /// Registers the Notchly system tray icon on the given owner window.
    pub fn new(hwnd: isize, callback_msg: u32) -> Result<Self, String> {
        let hwnd = HWND(hwnd as *mut c_void);

        let (icon, owned_icon) = match create_pill_icon() {
            Some(custom) => (custom, Some(custom)),
            None => {
                let fallback = unsafe { LoadIconW(None, IDI_APPLICATION) }
                    .map_err(|e| format!("LoadIconW fallback failed: {e}"))?;
                (fallback, None)
            }
        };

        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: callback_msg,
            hIcon: icon,
            ..Default::default()
        };

        let tip: Vec<u16> = "Notchly".encode_utf16().collect();
        let copy_len = tip.len().min(nid.szTip.len().saturating_sub(1));
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        nid.szTip[copy_len] = 0;

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        if !added {
            if let Some(custom) = owned_icon {
                let _ = unsafe { DestroyIcon(custom) };
            }
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }

        Ok(Self { hwnd, owned_icon })
    }

    /// Handles `WM_TRAY_ICON` messages delivered to `WndProc`.
    ///
    /// Left-click toggles expand/collapse immediately; right-click opens the native
    /// Win32 context menu and returns the chosen [`TrayAction`], if any.
    pub fn handle_message(
        &self,
        lparam: isize,
        live_glass: bool,
        is_clear: bool,
    ) -> Option<TrayAction> {
        let msg = (lparam as u32) & 0xFFFF;
        match msg {
            WM_LBUTTONUP => Some(TrayAction::ToggleExpand),
            WM_RBUTTONUP | WM_CONTEXTMENU => self.show_context_menu(live_glass, is_clear),
            _ => None,
        }
    }

    fn show_context_menu(&self, live_glass: bool, is_clear: bool) -> Option<TrayAction> {
        let menu = unsafe { CreatePopupMenu() }.ok()?;

        let live_flags = MF_STRING | if live_glass { MF_CHECKED } else { MF_UNCHECKED };
        let preset_label = if is_clear {
            w!("Switch to Liquid Frosted")
        } else {
            w!("Switch to Liquid Clear")
        };

        unsafe {
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_SETTINGS, w!("Settings..."));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TOGGLE_EXPAND,
                w!("Toggle Expand / Collapse"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, live_flags, CMD_TOGGLE_LIVE_GLASS, w!("Live Glass"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE_PRESET, preset_label);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TOGGLE_SHAPE,
                w!("Switch Shape (Capsule / Notch)"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_SCREENSHOT,
                w!("Screenshot with Notchly"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("Quit Notchly"));
        }

        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pt) };

        // Required by Win32 so clicking outside the popup menu dismisses it reliably.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };

        let flags =
            (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN).0;
        let selected = unsafe { TrackPopupMenuEx(menu, flags, pt.x, pt.y, self.hwnd, None) };

        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
        let _ = unsafe { DestroyMenu(menu) };

        match selected.0 as usize {
            CMD_OPEN_SETTINGS => Some(TrayAction::OpenSettings),
            CMD_TOGGLE_EXPAND => Some(TrayAction::ToggleExpand),
            CMD_TOGGLE_LIVE_GLASS => Some(TrayAction::ToggleLiveGlass),
            CMD_TOGGLE_PRESET => Some(TrayAction::TogglePreset),
            CMD_TOGGLE_SHAPE => Some(TrayAction::ToggleShape),
            CMD_SCREENSHOT => Some(TrayAction::ScreenshotWithNotchly),
            CMD_QUIT => Some(TrayAction::Quit),
            _ => None,
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };

        if let Some(icon) = self.owned_icon.take() {
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}

/// Renders a crisp 32x32 anti-aliased Liquid Glass pill icon for the Windows 11 tray.
fn create_pill_icon() -> Option<HICON> {
    const SIZE: i32 = 32;
    const USIZE: usize = 32;

    let bmi = BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: SIZE,
        bV5Height: -SIZE, // Top-down DIB
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        ..Default::default()
    };

    let hdc = unsafe { GetDC(None) };
    let mut bits_ptr: *mut c_void = ptr::null_mut();
    let color_bmp: HBITMAP = unsafe {
        CreateDIBSection(
            Some(hdc),
            (&raw const bmi).cast(),
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        )
    }
    .ok()?;
    let _ = unsafe { ReleaseDC(None, hdc) };

    if bits_ptr.is_null() {
        let _ = unsafe { DeleteObject(color_bmp.into()) };
        return None;
    }

    // Paint an anti-aliased horizontal capsule (Dynamic Island silhouette) with a crisp
    // light specular rim so it remains legible on both dark and light Windows 11 taskbars.
    let pixels =
        unsafe { std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), USIZE * USIZE * 4) };
    let cx = 15.5_f32;
    let cy = 15.5_f32;
    let half_w = 13.5_f32;
    let half_h = 6.5_f32;
    let radius = half_h;

    for y in 0..USIZE {
        for x in 0..USIZE {
            let px = x as f32 - cx;
            let py = y as f32 - cy;

            // Capsule signed distance field (exact rounded rectangle with r = half_h).
            let qx = px.abs() - (half_w - radius);
            let qy = py.abs() - (half_h - radius);
            let outside = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - radius;

            let coverage = (0.75 - outside).clamp(0.0, 1.0);
            let idx = (y * USIZE + x) * 4;
            if coverage <= 0.0 {
                pixels[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }

            // Soft rim highlight around the outer 1.6 px border + tiny lens dot on the right.
            let rim = (1.0 - (outside + 1.6).abs() / 1.6).clamp(0.0, 1.0);
            let lens_dist = (px - 7.5).hypot(py);
            let lens = (2.1 - lens_dist).clamp(0.0, 1.0);

            let base_r = 24.0_f32;
            let base_g = 27.0_f32;
            let base_b = 34.0_f32;

            let rim_mix = (rim * 0.85 + lens * 0.65).clamp(0.0, 1.0);
            let r = (base_r + (245.0 - base_r) * rim_mix).round() as u8;
            let g = (base_g + (248.0 - base_g) * rim_mix).round() as u8;
            let b = (base_b + (255.0 - base_b) * rim_mix).round() as u8;
            let a = (coverage * 255.0).round() as u8;

            // BGRA byte order.
            pixels[idx] = b;
            pixels[idx + 1] = g;
            pixels[idx + 2] = r;
            pixels[idx + 3] = a;
        }
    }

    let mask_bmp = unsafe { CreateBitmap(SIZE, SIZE, 1, 1, None) };
    if mask_bmp.0.is_null() {
        let _ = unsafe { DeleteObject(color_bmp.into()) };
        return None;
    }

    let icon_info = ICONINFO {
        fIcon: TRUE,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };

    let icon = unsafe { CreateIconIndirect(&icon_info) }.ok();
    let _ = unsafe { DeleteObject(color_bmp.into()) };
    let _ = unsafe { DeleteObject(mask_bmp.into()) };
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_custom_pill_tray_icon_cleanly() {
        let icon =
            create_pill_icon().expect("CreateIconIndirect should succeed for 32x32 ARGB pill");
        assert!(!icon.0.is_null());
        unsafe {
            DestroyIcon(icon).expect("DestroyIcon should succeed");
        }
    }
}
