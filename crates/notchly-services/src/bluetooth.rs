//! Native Windows 11 Bluetooth paired/connected device enumeration.
//!
//! Uses `windows::Win32::Devices::Bluetooth` (`BluetoothFindFirstDevice` / `BluetoothFindNextDevice`)
//! without active radio inquiry so enumeration stays fast and battery-friendly.

use std::collections::HashMap;

use notchly_core::BluetoothDevice;
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
    BluetoothFindFirstDevice, BluetoothFindNextDevice, HBLUETOOTH_DEVICE_FIND,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BOOL, PCWSTR, w};

/// Native Windows Bluetooth device picker service.
#[derive(Debug, Default)]
pub struct BluetoothService;

impl BluetoothService {
    /// Creates a lightweight stateless handle to Windows native Bluetooth APIs.
    pub fn new() -> Self {
        Self
    }

    /// Lists authenticated, remembered, and connected Bluetooth devices without active inquiry.
    ///
    /// Sorts connected devices first, then alphabetically by display name.
    pub fn list_devices(&self) -> Vec<BluetoothDevice> {
        let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: BOOL(1),
            fReturnRemembered: BOOL(1),
            fReturnUnknown: BOOL(0),
            fReturnConnected: BOOL(1),
            fIssueInquiry: BOOL(0),
            cTimeoutMultiplier: 0,
            hRadio: HANDLE::default(),
        };

        let mut info: BLUETOOTH_DEVICE_INFO = unsafe { std::mem::zeroed() };
        info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;

        let Ok(find_handle) = (unsafe { BluetoothFindFirstDevice(&params, &mut info) }) else {
            return Vec::new();
        };
        let _guard = BluetoothFindGuard(find_handle);

        let mut by_addr: HashMap<u64, BluetoothDevice> = HashMap::new();
        loop {
            let address = unsafe { info.Address.Anonymous.ullLong };
            let raw_name = utf16_nul_to_string(&info.szName).trim().to_string();
            let name = if raw_name.is_empty() {
                format_bluetooth_address(address)
            } else {
                raw_name
            };
            let connected = info.fConnected.as_bool();
            let kind_label = classify_bluetooth_device(info.ulClassofDevice).to_string();

            by_addr
                .entry(address)
                .and_modify(|existing| {
                    existing.connected |= connected;
                })
                .or_insert(BluetoothDevice {
                    name,
                    address,
                    connected,
                    battery_percent: None,
                    kind_label,
                });

            info = unsafe { std::mem::zeroed() };
            info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
            if unsafe { BluetoothFindNextDevice(find_handle, &mut info) }.is_err() {
                break;
            }
        }

        let mut devices: Vec<BluetoothDevice> = by_addr.into_values().collect();
        devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        devices
    }

    /// Opens Windows 11 Bluetooth & devices Settings (`ms-settings:bluetooth`).
    pub fn open_bluetooth_settings() {
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:bluetooth"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// Maps a Bluetooth `ulClassofDevice` (CoD) bitfield to a concise human-readable label.
///
/// Follows Bluetooth SIG Baseband Assigned Numbers:
/// - Major Device Class: bits 12..8 (`(cod >> 8) & 0x1F`)
/// - Peripheral Minor Class top bits: bits 7..6 (`(cod >> 6) & 0x03`)
pub(crate) fn classify_bluetooth_device(cod: u32) -> &'static str {
    let major = (cod >> 8) & 0x1F;
    match major {
        0x04 => "Audio",
        0x02 => "Phone",
        0x05 => {
            // Peripheral major class: bit 6 = keyboard, bit 7 = pointing device (mouse).
            let peripheral_subtype = (cod >> 6) & 0x03;
            match peripheral_subtype {
                0b01 | 0b11 => "Keyboard",
                0b10 => "Mouse",
                _ => "Peripheral",
            }
        }
        _ => "Device",
    }
}

fn utf16_nul_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn format_bluetooth_address(addr: u64) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        (addr >> 40) & 0xFF,
        (addr >> 32) & 0xFF,
        (addr >> 24) & 0xFF,
        (addr >> 16) & 0xFF,
        (addr >> 8) & 0xFF,
        addr & 0xFF,
    )
}

/// RAII guard closing `HBLUETOOTH_DEVICE_FIND` via `BluetoothFindDeviceClose`.
struct BluetoothFindGuard(HBLUETOOTH_DEVICE_FIND);

impl Drop for BluetoothFindGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = BluetoothFindDeviceClose(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_bluetooth_device_classes_accurately() {
        // Major 0x04 = Audio/Video (e.g. Headphones/AirPods/Speaker)
        assert_eq!(classify_bluetooth_device(0x24_0404), "Audio");
        assert_eq!(classify_bluetooth_device(0x00_0418), "Audio");

        // Major 0x02 = Phone
        assert_eq!(classify_bluetooth_device(0x5A_020C), "Phone");

        // Major 0x05 = Peripheral: keyboard (bit 6), mouse (bit 7), combo (bits 6|7), gamepad (0)
        assert_eq!(classify_bluetooth_device(0x00_0540), "Keyboard");
        assert_eq!(classify_bluetooth_device(0x00_05C0), "Keyboard");
        assert_eq!(classify_bluetooth_device(0x00_0580), "Mouse");
        assert_eq!(classify_bluetooth_device(0x00_0508), "Peripheral");

        // Other / unknown major classes fall back to "Device"
        assert_eq!(classify_bluetooth_device(0x00_010C), "Device");
        assert_eq!(classify_bluetooth_device(0x00_0000), "Device");
    }

    #[test]
    fn list_devices_runs_without_panicking() {
        let svc = BluetoothService::new();
        let devices = svc.list_devices();
        for dev in devices {
            assert!(!dev.name.is_empty());
            assert!(!dev.kind_label.is_empty());
        }
    }
}
