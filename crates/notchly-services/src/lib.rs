//! Clean-room Windows 11 OS services for Notchly:
//! - GSMTC Media (`media`) with honest timeline detection & 192px Lanczos3 artwork
//! - WASAPI Audio (`audio`) master volume, peak meter, per-app mixer & output switcher
//! - Native Controls (`controls`) COM WMI `< 1 ms` brightness, WinRT radios, Dark Mode, Keep Awake
//! - Native Wi-Fi Picker (`wifi`) via Windows WLAN API
//! - Native Bluetooth Picker (`bluetooth`) via Windows Bluetooth API
//! - Live Watchers (`watchers`) for Lock Keys, Mic/Cam Privacy Dots, and Downloads
//! - Battery/Power (`power`), System/Network Sparklines (`system`), Clipboard (`clipboard`),
//!   File Shelf (`shelf`), Fullscreen Auto-Hide (`fullscreen`), and System Tray (`tray`).

pub mod audio;
pub mod bluetooth;
pub mod clipboard;
pub mod controls;
pub mod fullscreen;
pub mod media;
pub mod power;
pub mod shelf;
pub mod system;
pub mod tray;
pub mod watchers;
pub mod wifi;
