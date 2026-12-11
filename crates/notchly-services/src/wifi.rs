//! Native Windows 11 WLAN Wi-Fi network discovery, scanning, and profile connection.
//!
//! Uses `windows::Win32::NetworkManagement::WiFi` directly with RAII guards for every
//! WLAN handle and buffer (`WlanCloseHandle` / `WlanFreeMemory`).

use std::collections::HashMap;
use std::ffi::c_void;

use notchly_core::WifiNetwork;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanConnect, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan,
    wlan_connection_mode_profile,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

/// Native Windows WLAN API service for listing, scanning, and connecting Wi-Fi networks.
#[derive(Debug, Default)]
pub struct WifiService;

impl WifiService {
    /// Creates a lightweight stateless handle to Windows native WLAN APIs.
    pub fn new() -> Self {
        Self
    }

    /// Lists available and connected Wi-Fi networks across all active WLAN interfaces.
    ///
    /// Deduplicates SSIDs keeping the strongest signal (and preserving `connected` /
    /// `has_profile` / `secured` flags), sorted with connected networks first and then by
    /// descending signal strength.
    pub fn list_networks(&self) -> Vec<WifiNetwork> {
        let Some(handle) = WlanHandle::open() else {
            return Vec::new();
        };
        let Some(ifaces) = handle.enum_interfaces() else {
            return Vec::new();
        };

        let mut raw = Vec::new();
        let iface_count = unsafe { (*ifaces.as_ptr()).dwNumberOfItems } as usize;
        let iface_base = unsafe { (*ifaces.as_ptr()).InterfaceInfo.as_ptr() };

        for i in 0..iface_count {
            let guid = unsafe { (*iface_base.add(i)).InterfaceGuid };
            let Some(net_list) = handle.available_networks(&guid) else {
                continue;
            };

            let net_count = unsafe { (*net_list.as_ptr()).dwNumberOfItems } as usize;
            let net_base = unsafe { (*net_list.as_ptr()).Network.as_ptr() };

            for j in 0..net_count {
                let net = unsafe { &*net_base.add(j) };
                let ssid_len = (net.dot11Ssid.uSSIDLength as usize).min(net.dot11Ssid.ucSSID.len());
                if ssid_len == 0 {
                    continue;
                }
                let ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..ssid_len])
                    .trim()
                    .to_string();
                if ssid.is_empty() {
                    continue;
                }

                let profile_name = utf16_nul_to_string(&net.strProfileName);
                raw.push(WifiNetwork {
                    ssid,
                    signal_percent: net.wlanSignalQuality.min(100) as u8,
                    secured: net.bSecurityEnabled.as_bool(),
                    connected: (net.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0,
                    has_profile: !profile_name.is_empty(),
                });
            }
        }

        normalize_networks(raw)
    }

    /// Triggers a non-blocking WLAN scan across all active Wi-Fi interfaces so nearby
    /// networks refresh cleanly.
    pub fn trigger_scan(&self) {
        let Some(handle) = WlanHandle::open() else {
            return;
        };
        let Some(ifaces) = handle.enum_interfaces() else {
            return;
        };

        let iface_count = unsafe { (*ifaces.as_ptr()).dwNumberOfItems } as usize;
        let iface_base = unsafe { (*ifaces.as_ptr()).InterfaceInfo.as_ptr() };

        for i in 0..iface_count {
            let guid = unsafe { (*iface_base.add(i)).InterfaceGuid };
            unsafe {
                let _ = WlanScan(handle.0, &guid, None, None, None);
            }
        }
    }

    /// Connects to a Wi-Fi network by SSID.
    ///
    /// - If a saved Windows WLAN profile matches `ssid`, initiates connection directly via
    ///   `WlanConnect` (`wlan_connection_mode_profile`).
    /// - If no saved profile exists (e.g. password required), opens Windows 11 Wi-Fi Settings
    ///   (`ms-settings:network-wifi`) so the user can authenticate securely.
    pub fn connect_network(&self, ssid: &str) -> Result<(), String> {
        let Some(handle) = WlanHandle::open() else {
            return Err("Failed to open Windows WLAN handle".to_string());
        };
        let Some(ifaces) = handle.enum_interfaces() else {
            return Err("Failed to enumerate Wi-Fi interfaces".to_string());
        };

        let iface_count = unsafe { (*ifaces.as_ptr()).dwNumberOfItems } as usize;
        let iface_base = unsafe { (*ifaces.as_ptr()).InterfaceInfo.as_ptr() };

        for i in 0..iface_count {
            let guid = unsafe { (*iface_base.add(i)).InterfaceGuid };
            let Some(net_list) = handle.available_networks(&guid) else {
                continue;
            };

            let net_count = unsafe { (*net_list.as_ptr()).dwNumberOfItems } as usize;
            let net_base = unsafe { (*net_list.as_ptr()).Network.as_ptr() };

            for j in 0..net_count {
                let net = unsafe { &*net_base.add(j) };
                let ssid_len = (net.dot11Ssid.uSSIDLength as usize).min(net.dot11Ssid.ucSSID.len());
                if ssid_len == 0 {
                    continue;
                }
                let entry_ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..ssid_len]);
                if entry_ssid.trim() != ssid {
                    continue;
                }

                let profile_name = utf16_nul_to_string(&net.strProfileName);
                if profile_name.is_empty() {
                    continue;
                }

                let mut profile_wide: Vec<u16> = profile_name.encode_utf16().collect();
                profile_wide.push(0);

                let params = WLAN_CONNECTION_PARAMETERS {
                    wlanConnectionMode: wlan_connection_mode_profile,
                    strProfile: PCWSTR(profile_wide.as_ptr()),
                    pDot11Ssid: std::ptr::null_mut(),
                    pDesiredBssidList: std::ptr::null_mut(),
                    dot11BssType: net.dot11BssType,
                    dwFlags: 0,
                };

                let status = unsafe { WlanConnect(handle.0, &guid, &params, None) };
                if status == ERROR_SUCCESS.0 {
                    return Ok(());
                }
                return Err(format!("WlanConnect failed with Win32 error {status}"));
            }
        }

        // No saved profile found — hand off to Windows 11 Wi-Fi Settings for credential entry.
        Self::open_wifi_settings();
        Ok(())
    }

    /// Disconnects active Wi-Fi interfaces via `WlanDisconnect`.
    pub fn disconnect(&self) -> Result<(), String> {
        let Some(handle) = WlanHandle::open() else {
            return Err("Failed to open Windows WLAN handle".to_string());
        };
        let Some(ifaces) = handle.enum_interfaces() else {
            return Err("Failed to enumerate Wi-Fi interfaces".to_string());
        };

        let iface_count = unsafe { (*ifaces.as_ptr()).dwNumberOfItems } as usize;
        if iface_count == 0 {
            return Err("No Wi-Fi interfaces available".to_string());
        }
        let iface_base = unsafe { (*ifaces.as_ptr()).InterfaceInfo.as_ptr() };

        let mut last_err: Option<u32> = None;
        let mut disconnected_any = false;
        for i in 0..iface_count {
            let guid = unsafe { (*iface_base.add(i)).InterfaceGuid };
            let status = unsafe { WlanDisconnect(handle.0, &guid, None) };
            if status == ERROR_SUCCESS.0 {
                disconnected_any = true;
            } else {
                last_err = Some(status);
            }
        }

        if disconnected_any {
            Ok(())
        } else {
            Err(format!(
                "WlanDisconnect failed with Win32 error {}",
                last_err.unwrap_or(0)
            ))
        }
    }

    /// Opens Windows 11 Wi-Fi Settings (`ms-settings:network-wifi`).
    pub fn open_wifi_settings() {
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:network-wifi"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// Deduplicates networks by SSID (keeping max signal & merging flags) and sorts connected first,
/// then signal quality descending, then SSID ascending.
pub(crate) fn normalize_networks(raw: Vec<WifiNetwork>) -> Vec<WifiNetwork> {
    let mut by_ssid: HashMap<String, WifiNetwork> = HashMap::new();
    for item in raw {
        if item.ssid.is_empty() {
            continue;
        }
        by_ssid
            .entry(item.ssid.clone())
            .and_modify(|existing| {
                if item.signal_percent > existing.signal_percent {
                    existing.signal_percent = item.signal_percent;
                }
                existing.connected |= item.connected;
                existing.has_profile |= item.has_profile;
                existing.secured |= item.secured;
            })
            .or_insert(item);
    }

    let mut out: Vec<WifiNetwork> = by_ssid.into_values().collect();
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal_percent.cmp(&a.signal_percent))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    out
}

fn utf16_nul_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// RAII wrapper around a Windows WLAN client `HANDLE`.
struct WlanHandle(HANDLE);

impl WlanHandle {
    fn open() -> Option<Self> {
        let mut negotiated = 0u32;
        let mut handle = HANDLE::default();
        let status = unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) };
        if status == ERROR_SUCCESS.0 && !handle.is_invalid() {
            Some(Self(handle))
        } else {
            None
        }
    }

    fn enum_interfaces(&self) -> Option<WlanMemory<WLAN_INTERFACE_INFO_LIST>> {
        let mut ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let status = unsafe { WlanEnumInterfaces(self.0, None, &mut ptr) };
        if status == ERROR_SUCCESS.0 && !ptr.is_null() {
            Some(WlanMemory(ptr))
        } else {
            None
        }
    }

    fn available_networks(
        &self,
        guid: &windows::core::GUID,
    ) -> Option<WlanMemory<WLAN_AVAILABLE_NETWORK_LIST>> {
        let mut ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        let status = unsafe { WlanGetAvailableNetworkList(self.0, guid, 0, None, &mut ptr) };
        if status == ERROR_SUCCESS.0 && !ptr.is_null() {
            Some(WlanMemory(ptr))
        } else {
            None
        }
    }
}

impl Drop for WlanHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = WlanCloseHandle(self.0, None);
            }
        }
    }
}

/// RAII wrapper around buffers allocated by Windows WLAN APIs (`WlanFreeMemory`).
struct WlanMemory<T>(*mut T);

impl<T> WlanMemory<T> {
    fn as_ptr(&self) -> *const T {
        self.0
    }
}

impl<T> Drop for WlanMemory<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WlanFreeMemory(self.0 as *const c_void);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_and_sorts_wifi_networks() {
        let raw = vec![
            WifiNetwork {
                ssid: "CafeGuest".into(),
                signal_percent: 45,
                secured: false,
                connected: false,
                has_profile: false,
            },
            WifiNetwork {
                ssid: "HomeWiFi".into(),
                signal_percent: 62,
                secured: true,
                connected: false,
                has_profile: true,
            },
            WifiNetwork {
                ssid: "HomeWiFi".into(),
                signal_percent: 84,
                secured: true,
                connected: true,
                has_profile: true,
            },
            WifiNetwork {
                ssid: "Office5G".into(),
                signal_percent: 95,
                secured: true,
                connected: false,
                has_profile: false,
            },
            WifiNetwork {
                ssid: "CafeGuest".into(),
                signal_percent: 70,
                secured: false,
                connected: false,
                has_profile: false,
            },
        ];

        let normalized = normalize_networks(raw);
        assert_eq!(normalized.len(), 3);

        // Connected network always comes first even if another SSID has stronger signal.
        assert_eq!(normalized[0].ssid, "HomeWiFi");
        assert!(normalized[0].connected);
        assert_eq!(normalized[0].signal_percent, 84);
        assert!(normalized[0].has_profile);

        // Remaining networks sorted by signal descending.
        assert_eq!(normalized[1].ssid, "Office5G");
        assert_eq!(normalized[1].signal_percent, 95);

        // Deduplicated CafeGuest kept its highest signal (70%).
        assert_eq!(normalized[2].ssid, "CafeGuest");
        assert_eq!(normalized[2].signal_percent, 70);
    }

    #[test]
    fn list_networks_runs_without_panicking() {
        let svc = WifiService::new();
        let nets = svc.list_networks();
        for net in nets {
            assert!(!net.ssid.is_empty());
            assert!(net.signal_percent <= 100);
        }
    }
}
