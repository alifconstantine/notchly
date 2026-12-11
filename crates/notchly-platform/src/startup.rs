//! Safe per-user Windows 11 integration helpers (zero admin rights):
//! - `Start with Windows` via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//! - Live process memory telemetry via `GetProcessMemoryInfo`
//! - On-demand spawning/focusing of the isolated WebView2 Settings child process (`--settings-ui`)
//! - Opening the config directory in Windows File Explorer

use std::mem::size_of;
use std::path::Path;
use std::process::Command;

use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::{PCWSTR, w};

const RUN_SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("Notchly");

/// Window title used by `notchly-settings-host` so re-clicking Settings focuses the open window.
pub const SETTINGS_WINDOW_TITLE: &str = "Notchly Settings";

/// Returns whether Notchly is registered in the current user's Windows sign-in Run key.
pub fn is_startup_enabled() -> bool {
    let mut hkey = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_SUBKEY,
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if opened.is_err() {
        return false;
    }
    let mut size: u32 = 0;
    let exists = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    }
    .is_ok()
        && size > 2;
    let _ = unsafe { RegCloseKey(hkey) };
    exists
}

/// Enables or disables per-user `Start with Windows` (no UAC elevation required).
pub fn set_startup_enabled(enable: bool) -> Result<(), String> {
    let mut hkey = HKEY::default();
    unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_SUBKEY,
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    }
    .ok()
    .map_err(|e| format!("Failed to open HKCU Run key: {e}"))?;

    let result = if enable {
        let exe =
            std::env::current_exe().map_err(|e| format!("Failed to locate notchly.exe: {e}"))?;
        let cmd = format!("\"{}\"", exe.display());
        let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe {
            std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * size_of::<u16>())
        };
        unsafe { RegSetValueExW(hkey, RUN_VALUE, Some(0), REG_SZ, Some(bytes)) }
            .ok()
            .map_err(|e| format!("Failed to write HKCU Run value: {e}"))
    } else {
        let _ = unsafe { RegDeleteValueW(hkey, RUN_VALUE) };
        Ok(())
    };

    let _ = unsafe { RegCloseKey(hkey) };
    result
}

/// Returns the current process working set RAM in megabytes (`MB`).
pub fn current_process_ram_mb() -> f32 {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    }
    .is_ok();
    if ok {
        counters.WorkingSetSize as f32 / (1024.0 * 1024.0)
    } else {
        0.0
    }
}

/// Opens a folder cleanly in Windows File Explorer.
pub fn open_folder_in_explorer(dir: &Path) {
    let _ = Command::new("explorer.exe").arg(dir).spawn();
}

/// Focuses the existing Settings window if already open, or spawns the isolated
/// on-demand WebView2 child process (`notchly.exe --settings-ui`).
pub fn launch_or_focus_settings_window() -> Result<(), String> {
    let title_wide: Vec<u16> = SETTINGS_WINDOW_TITLE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_wide.as_ptr())) }
        && !hwnd.is_invalid()
    {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        return Ok(());
    }

    let exe =
        std::env::current_exe().map_err(|e| format!("Failed to resolve notchly.exe path: {e}"))?;
    Command::new(exe)
        .arg("--settings-ui")
        .spawn()
        .map_err(|e| format!("Failed to launch Settings child process: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_process_ram_and_startup_cleanly() {
        let ram = current_process_ram_mb();
        assert!(ram > 0.0 && ram < 4096.0);
        let _ = is_startup_enabled();
    }
}
