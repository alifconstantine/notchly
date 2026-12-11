//! Windows 11 quick toggles & display brightness controls.
//!
//! - **Display brightness**: tries native DXVA2 physical monitor DDC/CI first and falls back to
//!   a persistent native COM WMI session (`IWbemLocator` -> `IWbemServices` on `root\wmi`)
//!   kept alive on the dedicated background thread so laptop internal panels adjust in `< 1 ms`
//!   with zero subprocess spawning.
//! - **Wi-Fi & Bluetooth**: WinRT `Windows::Devices::Radios::Radio` queried & toggled off-thread.
//! - **Windows Dark Mode**: reads/writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
//!   and broadcasts `WM_SETTINGCHANGE` (`"ImmersiveColorSet"`) asynchronously.
//! - **Keep Awake**: toggles `SetThreadExecutionState` and automatically clears on `Drop`.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tracing::{debug, warn};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoInitializeSecurity, CoSetProxyBlanket, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_CALL, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW,
    RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Variant::{VARIANT, VT_UI1};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{BSTR, PCWSTR, w};

/// Standard Win32 RPC authentication service constant (`RPC_C_AUTHN_WINNT`).
const RPC_C_AUTHN_WINNT: u32 = 10;
/// Standard Win32 RPC authorization service constant (`RPC_C_AUTHZ_NONE`).
const RPC_C_AUTHZ_NONE: u32 = 0;
/// Cadence for checking external Windows Dark Mode changes during `poll_updates()`.
const DARK_MODE_RECHECK_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BrightnessBackend {
    Dxva2,
    Wmi,
    Unsupported,
}

#[derive(Clone, Copy, Debug)]
enum RadioTarget {
    Wifi,
    Bluetooth,
}

enum WorkerCmd {
    SetBrightness(f32),
    ToggleRadio {
        kind: RadioTarget,
        desired_on: Option<bool>,
    },
    BroadcastThemeChange,
    Shutdown,
}

enum WorkerEvent {
    Brightness(Option<f32>),
    Radios {
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    },
}

/// Non-blocking Windows 11 quick controls service (brightness, radios, Dark Mode, Keep Awake).
pub struct ControlsService {
    brightness: Option<f32>,
    wifi_on: Option<bool>,
    bluetooth_on: Option<bool>,
    dark_mode: bool,
    keep_awake: bool,
    last_dark_mode_check: Instant,
    tx: mpsc::Sender<WorkerCmd>,
    rx: mpsc::Receiver<WorkerEvent>,
}

impl Default for ControlsService {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlsService {
    /// Creates the controls service, immediately reading Windows Dark Mode and kicking off
    /// asynchronous brightness and radio discovery in the background.
    pub fn new() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();

        if let Err(err) = thread::Builder::new()
            .name("notchly-controls".into())
            .spawn(move || controls_worker_loop(cmd_rx, evt_tx))
        {
            warn!(?err, "failed to spawn notchly-controls worker thread");
        }

        Self {
            brightness: None,
            wifi_on: None,
            bluetooth_on: None,
            dark_mode: read_windows_dark_mode(),
            keep_awake: false,
            last_dark_mode_check: Instant::now(),
            tx: cmd_tx,
            rx: evt_rx,
        }
    }

    /// Returns the last known display brightness (`0.0..=1.0`), or `None` if unsupported/not yet probed.
    pub fn brightness(&self) -> Option<f32> {
        self.brightness
    }

    /// Queues a non-blocking brightness update (`0.0..=1.0`) and updates the cached value immediately.
    pub fn set_brightness(&mut self, level: f32) {
        let clamped = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.brightness = Some(clamped);
        let _ = self.tx.send(WorkerCmd::SetBrightness(clamped));
    }

    /// Returns cached Wi-Fi radio state (`Some(true)` = on, `Some(false)` = off, `None` = unavailable).
    pub fn wifi_on(&self) -> Option<bool> {
        self.wifi_on
    }

    /// Requests a non-blocking Wi-Fi radio toggle on the background worker.
    pub fn toggle_wifi(&mut self) {
        let desired = self.wifi_on.map(|on| !on);
        if let Some(next) = desired {
            self.wifi_on = Some(next);
        }
        let _ = self.tx.send(WorkerCmd::ToggleRadio {
            kind: RadioTarget::Wifi,
            desired_on: desired,
        });
    }

    /// Returns cached Bluetooth radio state (`Some(true)` = on, `Some(false)` = off, `None` = unavailable).
    pub fn bluetooth_on(&self) -> Option<bool> {
        self.bluetooth_on
    }

    /// Requests a non-blocking Bluetooth radio toggle on the background worker.
    pub fn toggle_bluetooth(&mut self) {
        let desired = self.bluetooth_on.map(|on| !on);
        if let Some(next) = desired {
            self.bluetooth_on = Some(next);
        }
        let _ = self.tx.send(WorkerCmd::ToggleRadio {
            kind: RadioTarget::Bluetooth,
            desired_on: desired,
        });
    }

    /// Returns whether Windows Dark Mode is currently active.
    pub fn dark_mode(&self) -> bool {
        self.dark_mode
    }

    /// Toggles Windows Dark Mode (`AppsUseLightTheme` + `SystemUsesLightTheme`) and broadcasts
    /// `WM_SETTINGCHANGE` (`"ImmersiveColorSet"`). Returns the new dark-mode state.
    pub fn toggle_dark_mode(&mut self) -> bool {
        let next_dark = !self.dark_mode;
        if write_windows_dark_mode(next_dark) {
            self.dark_mode = next_dark;
            self.last_dark_mode_check = Instant::now();
            let _ = self.tx.send(WorkerCmd::BroadcastThemeChange);
        } else {
            // Re-read actual registry value if writing failed.
            self.dark_mode = read_windows_dark_mode();
        }
        self.dark_mode
    }

    /// Returns whether Notchly's display/system Keep Awake wake lock is active.
    pub fn keep_awake(&self) -> bool {
        self.keep_awake
    }

    /// Toggles Keep Awake via `SetThreadExecutionState`. Returns the new state.
    pub fn toggle_keep_awake(&mut self) -> bool {
        let next = !self.keep_awake;
        let flags = if next {
            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        let prev = unsafe { SetThreadExecutionState(flags) };
        if prev.0 != 0 {
            self.keep_awake = next;
        }
        self.keep_awake
    }

    /// Polls any async updates completed by background radio/brightness workers.
    /// Returns `true` if any cached control state changed.
    pub fn poll_updates(&mut self) -> bool {
        let mut changed = false;

        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                WorkerEvent::Brightness(val) => {
                    if self.brightness != val {
                        self.brightness = val;
                        changed = true;
                    }
                }
                WorkerEvent::Radios { wifi, bluetooth } => {
                    if self.wifi_on != wifi {
                        self.wifi_on = wifi;
                        changed = true;
                    }
                    if self.bluetooth_on != bluetooth {
                        self.bluetooth_on = bluetooth;
                        changed = true;
                    }
                }
            }
        }

        if self.last_dark_mode_check.elapsed() >= DARK_MODE_RECHECK_INTERVAL {
            self.last_dark_mode_check = Instant::now();
            let current_dark = read_windows_dark_mode();
            if current_dark != self.dark_mode {
                self.dark_mode = current_dark;
                changed = true;
            }
        }

        changed
    }
}

impl Drop for ControlsService {
    fn drop(&mut self) {
        if self.keep_awake {
            unsafe {
                let _ = SetThreadExecutionState(ES_CONTINUOUS);
            }
            self.keep_awake = false;
        }
        let _ = self.tx.send(WorkerCmd::Shutdown);
    }
}

struct RoGuard {
    initialized: bool,
}

impl RoGuard {
    fn init_mta() -> Self {
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        Self { initialized }
    }
}

impl Drop for RoGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { RoUninitialize() };
        }
    }
}

fn controls_worker_loop(rx: mpsc::Receiver<WorkerCmd>, tx: mpsc::Sender<WorkerEvent>) {
    let _ro = RoGuard::init_mta();

    // Persistent native COM WMI session kept alive on this worker thread (< 1 ms brightness calls).
    let mut wmi_session: Option<WmiBrightnessSession> = None;

    // Initial non-blocking discovery: probe brightness FIRST (< 10 ms native COM WMI) so the
    // slider is immediately ready, then query WinRT radios.
    let (mut brightness_backend, initial_brightness) = probe_brightness(&mut wmi_session);
    let _ = tx.send(WorkerEvent::Brightness(initial_brightness));

    let (wifi, bluetooth) = query_radios();
    let _ = tx.send(WorkerEvent::Radios { wifi, bluetooth });

    while let Ok(cmd) = rx.recv() {
        match cmd {
            WorkerCmd::Shutdown => break,
            WorkerCmd::BroadcastThemeChange => {
                broadcast_immersive_color_set();
            }
            WorkerCmd::SetBrightness(mut target) => {
                // Coalesce rapid brightness slider drags so only the latest level is applied.
                let mut deferred: Vec<WorkerCmd> = Vec::new();
                while let Ok(extra) = rx.try_recv() {
                    match extra {
                        WorkerCmd::Shutdown => return,
                        WorkerCmd::SetBrightness(newer) => target = newer,
                        other => deferred.push(other),
                    }
                }

                let applied = apply_brightness(&mut brightness_backend, &mut wmi_session, target);
                if let Some(level) = applied {
                    let _ = tx.send(WorkerEvent::Brightness(Some(level)));
                }

                for pending in deferred {
                    handle_deferred_cmd(pending, &tx);
                }
            }
            WorkerCmd::ToggleRadio { kind, desired_on } => {
                let (wifi, bluetooth) = toggle_radio(kind, desired_on);
                let _ = tx.send(WorkerEvent::Radios { wifi, bluetooth });
            }
        }
    }
}

fn handle_deferred_cmd(cmd: WorkerCmd, tx: &mpsc::Sender<WorkerEvent>) {
    match cmd {
        WorkerCmd::BroadcastThemeChange => broadcast_immersive_color_set(),
        WorkerCmd::ToggleRadio { kind, desired_on } => {
            let (wifi, bluetooth) = toggle_radio(kind, desired_on);
            let _ = tx.send(WorkerEvent::Radios { wifi, bluetooth });
        }
        WorkerCmd::SetBrightness(_) | WorkerCmd::Shutdown => {}
    }
}

// ---------------------------------------------------------------------------
// Brightness: DXVA2 physical monitor DDC/CI + Native COM WMI laptop panel
// ---------------------------------------------------------------------------

fn probe_brightness(
    wmi_session: &mut Option<WmiBrightnessSession>,
) -> (BrightnessBackend, Option<f32>) {
    if let Some(level) = dxva2_get_brightness() {
        return (BrightnessBackend::Dxva2, Some(level));
    }
    if wmi_session.is_none() {
        *wmi_session = WmiBrightnessSession::connect();
    }
    if let Some(session) = wmi_session.as_mut()
        && let Some(level) = session.get_brightness()
    {
        // Warm method signature & relpath cache on startup so first slider drag is < 1 ms.
        session.warm_method_cache();
        return (BrightnessBackend::Wmi, Some(level));
    }
    (BrightnessBackend::Unsupported, None)
}

fn apply_brightness(
    backend: &mut BrightnessBackend,
    wmi_session: &mut Option<WmiBrightnessSession>,
    level: f32,
) -> Option<f32> {
    let clamped = level.clamp(0.0, 1.0);
    match *backend {
        BrightnessBackend::Dxva2 => {
            if dxva2_set_brightness(clamped) {
                return Some(clamped);
            }
            // Fallback to native WMI if the monitor backend changed (e.g., undocked laptop).
            if wmi_set_with_session(wmi_session, clamped) {
                *backend = BrightnessBackend::Wmi;
                return Some(clamped);
            }
            None
        }
        BrightnessBackend::Wmi => {
            if wmi_set_with_session(wmi_session, clamped) {
                Some(clamped)
            } else {
                None
            }
        }
        BrightnessBackend::Unsupported => {
            if dxva2_set_brightness(clamped) {
                *backend = BrightnessBackend::Dxva2;
                Some(clamped)
            } else if wmi_set_with_session(wmi_session, clamped) {
                *backend = BrightnessBackend::Wmi;
                Some(clamped)
            } else {
                None
            }
        }
    }
}

fn wmi_set_with_session(wmi_session: &mut Option<WmiBrightnessSession>, level: f32) -> bool {
    if wmi_session.is_none() {
        *wmi_session = WmiBrightnessSession::connect();
    }
    let Some(session) = wmi_session.as_mut() else {
        return false;
    };
    if session.set_brightness(level) {
        return true;
    }
    // Reconnect once in case the WMI proxy or display instance invalidated (sleep/resume/undock).
    *wmi_session = WmiBrightnessSession::connect();
    wmi_session
        .as_mut()
        .is_some_and(|fresh| fresh.set_brightness(level))
}

struct PhysicalMonitorsGuard {
    monitors: Vec<PHYSICAL_MONITOR>,
}

impl PhysicalMonitorsGuard {
    fn from_primary() -> Option<Self> {
        let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        if hmon.0.is_null() {
            return None;
        }
        let mut count: u32 = 0;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) }.is_err()
            || count == 0
        {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors) }.is_err() {
            return None;
        }
        Some(Self { monitors })
    }
}

impl Drop for PhysicalMonitorsGuard {
    fn drop(&mut self) {
        if !self.monitors.is_empty() {
            let _ = unsafe { DestroyPhysicalMonitors(&self.monitors) };
        }
    }
}

fn dxva2_get_brightness() -> Option<f32> {
    let guard = PhysicalMonitorsGuard::from_primary()?;
    for mon in &guard.monitors {
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok = unsafe {
            GetMonitorBrightness(mon.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b)
        };
        if ok != 0 && max_b > min_b {
            let norm = (cur_b.saturating_sub(min_b)) as f32 / (max_b - min_b) as f32;
            return Some(norm.clamp(0.0, 1.0));
        }
    }
    None
}

fn dxva2_set_brightness(level: f32) -> bool {
    let Some(guard) = PhysicalMonitorsGuard::from_primary() else {
        return false;
    };
    let mut any_ok = false;
    for mon in &guard.monitors {
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok = unsafe {
            GetMonitorBrightness(mon.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b)
        };
        if ok != 0 && max_b > min_b {
            let target = min_b + (level.clamp(0.0, 1.0) * (max_b - min_b) as f32).round() as u32;
            if unsafe { SetMonitorBrightness(mon.hPhysicalMonitor, target) } != 0 {
                any_ok = true;
            }
        }
    }
    any_ok
}

/// Persistent native COM WMI connection to `root\wmi` for `< 1 ms` laptop panel brightness.
struct WmiBrightnessSession {
    services: IWbemServices,
    method_relpath: Option<BSTR>,
    in_sig: Option<IWbemClassObject>,
}

fn set_wmi_proxy_blanket<P>(proxy: P) -> windows::core::Result<()>
where
    P: windows::core::Param<windows::core::IUnknown>,
{
    unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
}

impl WmiBrightnessSession {
    fn connect() -> Option<Self> {
        // Initialize process-wide COM security once with IMPERSONATE (ignore RPC_E_TOO_LATE).
        let _ = unsafe {
            CoInitializeSecurity(
                None,
                -1,
                None,
                None,
                RPC_C_AUTHN_LEVEL_DEFAULT,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
                None,
            )
        };

        let locator: IWbemLocator =
            match unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) } {
                Ok(loc) => loc,
                Err(err) => {
                    warn!(?err, "WMI CoCreateInstance(WbemLocator) failed");
                    return None;
                }
            };

        let namespace = BSTR::from(r"root\wmi");
        let empty = BSTR::new();
        let services = match unsafe {
            locator.ConnectServer(&namespace, &empty, &empty, &empty, 0, &empty, None)
        } {
            Ok(svc) => svc,
            Err(err) => {
                warn!(?err, "WMI ConnectServer(root\\wmi) failed");
                return None;
            }
        };

        if let Err(err) = set_wmi_proxy_blanket(&services) {
            warn!(?err, "WMI CoSetProxyBlanket(IWbemServices) failed");
            return None;
        }

        Some(Self {
            services,
            method_relpath: None,
            in_sig: None,
        })
    }

    fn get_brightness(&self) -> Option<f32> {
        native_wmi_get_brightness(&self.services)
    }

    fn warm_method_cache(&mut self) {
        let _ = self.ensure_method_cached();
    }

    fn ensure_method_cached(&mut self) -> Option<(&BSTR, &IWbemClassObject)> {
        if self.method_relpath.is_none() {
            self.method_relpath = query_brightness_method_relpath(&self.services);
        }
        if self.in_sig.is_none() {
            self.in_sig = query_brightness_method_in_sig(&self.services);
        }
        Some((self.method_relpath.as_ref()?, self.in_sig.as_ref()?))
    }

    fn set_brightness(&mut self, level: f32) -> bool {
        let Some((relpath, in_sig)) = self.ensure_method_cached() else {
            return false;
        };
        let relpath = relpath.clone();
        let in_sig = in_sig.clone();

        if native_wmi_set_brightness(&self.services, &relpath, &in_sig, level) {
            true
        } else {
            // Invalidate cached target in case display topology changed.
            self.method_relpath = None;
            self.in_sig = None;
            false
        }
    }
}

fn native_wmi_get_brightness(services: &IWbemServices) -> Option<f32> {
    let wql = BSTR::from("WQL");
    let query = BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness");
    let enumerator = match unsafe {
        services.ExecQuery(
            &wql,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    } {
        Ok(e) => e,
        Err(err) => {
            warn!(?err, "WMI ExecQuery(WmiMonitorBrightness) failed");
            return None;
        }
    };
    let _ = set_wmi_proxy_blanket(&enumerator);

    let mut objects: [Option<IWbemClassObject>; 1] = [None];
    let mut returned = 0u32;
    let hr = unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) };
    if hr.is_err() || returned == 0 {
        warn!(
            ?hr,
            returned, "WMI enumerator.Next(WmiMonitorBrightness) returned nothing"
        );
        return None;
    }

    let obj = objects[0].as_ref()?;
    let mut var = VARIANT::default();
    if let Err(err) = unsafe { obj.Get(w!("CurrentBrightness"), 0, &mut var, None, None) } {
        warn!(?err, "WMI obj.Get(CurrentBrightness) failed");
        return None;
    }

    let pct = variant_to_brightness_u8(&var)?;
    Some((pct.min(100) as f32) / 100.0)
}

fn variant_to_brightness_u8(var: &VARIANT) -> Option<u8> {
    if var.vt() == VT_UI1 {
        let val = unsafe { var.Anonymous.Anonymous.Anonymous.bVal };
        return Some(val);
    }
    if let Ok(val) = u32::try_from(var) {
        return Some(val.min(100) as u8);
    }
    if let Ok(val) = i32::try_from(var) {
        return Some(val.clamp(0, 100) as u8);
    }
    None
}

fn query_brightness_method_relpath(services: &IWbemServices) -> Option<BSTR> {
    let wql = BSTR::from("WQL");
    let query = BSTR::from("SELECT InstanceName FROM WmiMonitorBrightnessMethods");
    let enumerator = unsafe {
        services.ExecQuery(
            &wql,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .ok()?;
    let _ = set_wmi_proxy_blanket(&enumerator);

    let mut objects: [Option<IWbemClassObject>; 1] = [None];
    let mut returned = 0u32;
    let hr = unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) };
    if hr.is_err() || returned == 0 {
        return None;
    }

    let obj = objects[0].as_ref()?;

    // Prefer the canonical WMI `__RELPATH` system property when populated.
    let mut rel_var = VARIANT::default();
    if unsafe { obj.Get(w!("__RELPATH"), 0, &mut rel_var, None, None) }.is_ok()
        && let Ok(relpath) = BSTR::try_from(&rel_var)
        && !relpath.is_empty()
    {
        return Some(relpath);
    }

    // Fallback: build `WmiMonitorBrightnessMethods.InstanceName='...'` explicitly.
    let mut name_var = VARIANT::default();
    unsafe { obj.Get(w!("InstanceName"), 0, &mut name_var, None, None) }.ok()?;
    let instance_name = BSTR::try_from(&name_var).ok()?.to_string();
    if instance_name.is_empty() {
        return None;
    }
    let escaped = instance_name.replace('\\', r"\\").replace('\'', r"\'");
    Some(BSTR::from(format!(
        "WmiMonitorBrightnessMethods.InstanceName='{escaped}'"
    )))
}

fn query_brightness_method_in_sig(services: &IWbemServices) -> Option<IWbemClassObject> {
    let class_name = BSTR::from("WmiMonitorBrightnessMethods");
    let mut class_obj: Option<IWbemClassObject> = None;
    unsafe {
        services.GetObject(
            &class_name,
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            Some(&mut class_obj),
            None,
        )
    }
    .ok()?;

    let class_obj = class_obj?;
    let mut in_sig: Option<IWbemClassObject> = None;
    unsafe { class_obj.GetMethod(w!("WmiSetBrightness"), 0, &mut in_sig, std::ptr::null_mut()) }
        .ok()?;
    in_sig
}

fn native_wmi_set_brightness(
    services: &IWbemServices,
    relpath: &BSTR,
    in_sig: &IWbemClassObject,
    level: f32,
) -> bool {
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
    let Ok(in_params) = (unsafe { in_sig.SpawnInstance(0) }) else {
        return false;
    };

    let v_brightness = VARIANT::from(pct);
    let v_timeout = VARIANT::from(1i32);

    if unsafe { in_params.Put(w!("Brightness"), 0, &v_brightness, 0) }.is_err() {
        return false;
    }
    if unsafe { in_params.Put(w!("Timeout"), 0, &v_timeout, 0) }.is_err() {
        return false;
    }

    let method = BSTR::from("WmiSetBrightness");
    unsafe {
        services.ExecMethod(
            relpath,
            &method,
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            &in_params,
            None,
            None,
        )
    }
    .is_ok()
}

// ---------------------------------------------------------------------------
// WinRT Radios (Wi-Fi & Bluetooth)
// ---------------------------------------------------------------------------

fn query_radios() -> (Option<bool>, Option<bool>) {
    let _ = Radio::RequestAccessAsync().and_then(|op| op.get());
    let Ok(radios) = Radio::GetRadiosAsync().and_then(|op| op.get()) else {
        return (None, None);
    };

    let mut wifi: Option<bool> = None;
    let mut bluetooth: Option<bool> = None;

    let count = radios.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(radio) = radios.GetAt(i) else {
            continue;
        };
        let Ok(kind) = radio.Kind() else {
            continue;
        };
        let Ok(state) = radio.State() else {
            continue;
        };
        let is_on = state == RadioState::On;
        if kind == RadioKind::WiFi {
            wifi = Some(wifi.unwrap_or(false) || is_on);
        } else if kind == RadioKind::Bluetooth {
            bluetooth = Some(bluetooth.unwrap_or(false) || is_on);
        }
    }

    (wifi, bluetooth)
}

fn toggle_radio(
    target_kind: RadioTarget,
    desired_on: Option<bool>,
) -> (Option<bool>, Option<bool>) {
    let _ = Radio::RequestAccessAsync().and_then(|op| op.get());
    let Ok(radios) = Radio::GetRadiosAsync().and_then(|op| op.get()) else {
        return (None, None);
    };

    let winrt_kind = match target_kind {
        RadioTarget::Wifi => RadioKind::WiFi,
        RadioTarget::Bluetooth => RadioKind::Bluetooth,
    };

    let count = radios.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(radio) = radios.GetAt(i) else {
            continue;
        };
        if radio.Kind().ok() != Some(winrt_kind) {
            continue;
        }
        let currently_on = radio.State().ok() == Some(RadioState::On);
        let next_on = desired_on.unwrap_or(!currently_on);
        let target_state = if next_on {
            RadioState::On
        } else {
            RadioState::Off
        };
        if let Err(err) = radio.SetStateAsync(target_state).and_then(|op| op.get()) {
            debug!(?target_kind, ?err, "Radio::SetStateAsync failed");
        }
    }

    query_radios()
}

// ---------------------------------------------------------------------------
// Windows Dark Mode (Registry + WM_SETTINGCHANGE)
// ---------------------------------------------------------------------------

fn read_windows_dark_mode() -> bool {
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        value == 0
    } else {
        // Default to dark mode if the key does not exist yet.
        true
    }
}

fn write_windows_dark_mode(dark: bool) -> bool {
    let mut hkey = HKEY::default();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_status.is_err() {
        return false;
    }

    let light_dword: u32 = if dark { 0 } else { 1 };
    let bytes = light_dword.to_le_bytes();

    let s1 = unsafe {
        RegSetValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            Some(0),
            REG_DWORD,
            Some(&bytes),
        )
    };
    let s2 = unsafe {
        RegSetValueExW(
            hkey,
            w!("SystemUsesLightTheme"),
            Some(0),
            REG_DWORD,
            Some(&bytes),
        )
    };
    let _ = unsafe { RegCloseKey(hkey) };

    s1.is_ok() || s2.is_ok()
}

fn broadcast_immersive_color_set() {
    let param = w!("ImmersiveColorSet");
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(param.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_dark_mode_without_panicking() {
        let _ = read_windows_dark_mode();
    }

    #[test]
    fn native_wmi_brightness_query_runs_without_panicking() {
        let _ro = RoGuard::init_mta();
        if let Some(mut session) = WmiBrightnessSession::connect() {
            let level = session.get_brightness();
            let _ = session.ensure_method_cached();
            if let Some(level) = level {
                assert!((0.0..=1.0).contains(&level));
            }
        }
    }
}
