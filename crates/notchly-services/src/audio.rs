//! Windows 11 Core Audio (WASAPI) service for master volume, mute, mic mute,
//! speaker output peak metering, audio output switching, and per-app volume mixing.
//!
//! Privacy guarantee: this module **never** opens an audio capture stream or
//! records the microphone. Capture endpoints are only queried for their
//! `IAudioEndpointVolume` mute flag.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use notchly_core::state::{AppAudioSession, AudioOutputDevice};
use tracing::debug;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, E_POINTER, RPC_E_CHANGED_MODE, S_OK};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, ERole,
    IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR};

/// Minimum interval between re-checking whether Windows switched the default audio endpoint.
const DEVICE_RECHECK_INTERVAL: Duration = Duration::from_millis(1500);

/// Undocumented Windows `CPolicyConfigClient` CLSID used for switching the default audio endpoint.
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
/// Undocumented Windows `IPolicyConfig` IID (vtable slot 13 is `SetDefaultEndpoint`).
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

struct AudioCache {
    enumerator: Option<IMMDeviceEnumerator>,
    render_id: Option<String>,
    render_volume: Option<IAudioEndpointVolume>,
    render_meter: Option<IAudioMeterInformation>,
    last_render_check: Option<Instant>,
    capture_id: Option<String>,
    capture_volume: Option<IAudioEndpointVolume>,
    last_capture_check: Option<Instant>,
}

impl AudioCache {
    fn new() -> Self {
        let enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        Self {
            enumerator,
            render_id: None,
            render_volume: None,
            render_meter: None,
            last_render_check: None,
            capture_id: None,
            capture_volume: None,
            last_capture_check: None,
        }
    }

    fn ensure_enumerator(&mut self) -> Option<&IMMDeviceEnumerator> {
        if self.enumerator.is_none() {
            self.enumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        }
        self.enumerator.as_ref()
    }

    fn invalidate_render(&mut self) {
        self.render_id = None;
        self.render_volume = None;
        self.render_meter = None;
        self.last_render_check = None;
    }

    fn invalidate_capture(&mut self) {
        self.capture_id = None;
        self.capture_volume = None;
        self.last_capture_check = None;
    }

    fn ensure_render(&mut self, force: bool) {
        let needs_check = force
            || self.render_volume.is_none()
            || self.render_meter.is_none()
            || self
                .last_render_check
                .is_none_or(|t| t.elapsed() >= DEVICE_RECHECK_INTERVAL);

        if !needs_check {
            return;
        }

        self.last_render_check = Some(Instant::now());
        let Some(enumerator) = self.ensure_enumerator() else {
            self.invalidate_render();
            return;
        };

        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
            self.render_id = None;
            self.render_volume = None;
            self.render_meter = None;
            return;
        };

        let id = device_id(&device);
        if !force
            && id.is_some()
            && id == self.render_id
            && self.render_volume.is_some()
            && self.render_meter.is_some()
        {
            return;
        }

        let volume = unsafe { activate_endpoint::<IAudioEndpointVolume>(&device, CLSCTX_ALL) }.ok();
        let meter =
            unsafe { activate_endpoint::<IAudioMeterInformation>(&device, CLSCTX_ALL) }.ok();
        self.render_id = id;
        self.render_volume = volume;
        self.render_meter = meter;
    }

    fn ensure_capture(&mut self, force: bool) {
        let needs_check = force
            || self.capture_volume.is_none()
            || self
                .last_capture_check
                .is_none_or(|t| t.elapsed() >= DEVICE_RECHECK_INTERVAL);

        if !needs_check {
            return;
        }

        self.last_capture_check = Some(Instant::now());
        let Some(enumerator) = self.ensure_enumerator() else {
            self.invalidate_capture();
            return;
        };

        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }) else {
            self.capture_id = None;
            self.capture_volume = None;
            return;
        };

        let id = device_id(&device);
        if !force && id.is_some() && id == self.capture_id && self.capture_volume.is_some() {
            return;
        }

        // Only activate endpoint volume interface for mute state — never open an audio capture stream.
        let volume = unsafe { activate_endpoint::<IAudioEndpointVolume>(&device, CLSCTX_ALL) }.ok();
        self.capture_id = id;
        self.capture_volume = volume;
    }
}

/// Core Audio (WASAPI) volume, mute, mic-mute, and speaker peak meter service.
pub struct AudioService {
    com_initialized: bool,
    cache: Mutex<AudioCache>,
}

impl Default for AudioService {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioService {
    /// Initializes Core Audio access for the default render & capture endpoints.
    /// Never panics if no audio hardware is present.
    pub fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let com_initialized = hr.is_ok();
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            debug!(?hr, "CoInitializeEx returned error in AudioService::new");
        }

        Self {
            com_initialized,
            cache: Mutex::new(AudioCache::new()),
        }
    }

    /// Returns `(volume, muted)` for the default playback device (`volume` in `0.0..=1.0`).
    pub fn master_volume(&self) -> (f32, bool) {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::read_render_volume(&mut cache).unwrap_or((0.0, false))
    }

    /// Sets the default playback device master volume (`0.0..=1.0`).
    pub fn set_master_volume(&self, level: f32) {
        let clamped = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };

        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.ensure_render(false);

        let succeeded = cache.render_volume.as_ref().is_some_and(|v| {
            unsafe { v.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) }.is_ok()
        });

        if !succeeded {
            cache.invalidate_render();
            cache.ensure_render(true);
            if let Some(v) = cache.render_volume.as_ref() {
                let _ = unsafe { v.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) };
            }
        }
    }

    /// Adjusts the default playback device master volume by `delta` and returns the new `(volume, muted)`.
    /// Increasing volume while muted automatically unmutes, matching native Windows volume UX.
    pub fn adjust_master_volume(&self, delta: f32) -> (f32, bool) {
        let (current, muted) = self.master_volume();
        if !delta.is_finite() || delta == 0.0 {
            return (current, muted);
        }

        let target = (current + delta).clamp(0.0, 1.0);
        self.set_master_volume(target);

        if muted && delta > 0.0 {
            let mut cache = self
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            cache.ensure_render(false);
            if let Some(v) = cache.render_volume.as_ref() {
                let _ = unsafe { v.SetMute(false, std::ptr::null()) };
            }
        }

        self.master_volume()
    }

    /// Toggles mute on the default playback device and returns the new `(volume, muted)`.
    pub fn toggle_master_mute(&self) -> (f32, bool) {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (vol, muted) = match Self::read_render_volume(&mut cache) {
            Some(state) => state,
            None => return (0.0, false),
        };

        let next_muted = !muted;
        let succeeded = cache
            .render_volume
            .as_ref()
            .is_some_and(|v| unsafe { v.SetMute(next_muted, std::ptr::null()) }.is_ok());

        if !succeeded {
            cache.invalidate_render();
            cache.ensure_render(true);
            if let Some(v) = cache.render_volume.as_ref() {
                let _ = unsafe { v.SetMute(next_muted, std::ptr::null()) };
            }
        }

        Self::read_render_volume(&mut cache).unwrap_or((vol, next_muted))
    }

    /// Returns the instantaneous speaker output peak level (`0.0..=1.0`) for equalizer visuals.
    pub fn speaker_peak(&self) -> f32 {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.ensure_render(false);

        if let Some(meter) = cache.render_meter.as_ref()
            && let Ok(peak) = unsafe { meter.GetPeakValue() }
        {
            return sanitize_unit(peak);
        }

        // Retry once in case the default render device changed.
        cache.invalidate_render();
        cache.ensure_render(true);
        cache
            .render_meter
            .as_ref()
            .and_then(|meter| unsafe { meter.GetPeakValue() }.ok())
            .map(sanitize_unit)
            .unwrap_or(0.0)
    }

    /// Returns the default microphone mute state, or `None` if no capture device is available.
    pub fn mic_muted(&self) -> Option<bool> {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::read_capture_mute(&mut cache)
    }

    /// Toggles the default microphone mute state and returns the updated value, or `None` if unavailable.
    pub fn toggle_mic_mute(&self) -> Option<bool> {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = Self::read_capture_mute(&mut cache)?;
        let next = !current;

        let succeeded = cache
            .capture_volume
            .as_ref()
            .is_some_and(|v| unsafe { v.SetMute(next, std::ptr::null()) }.is_ok());

        if !succeeded {
            cache.invalidate_capture();
            cache.ensure_capture(true);
            let v = cache.capture_volume.as_ref()?;
            unsafe { v.SetMute(next, std::ptr::null()) }.ok()?;
        }

        Self::read_capture_mute(&mut cache).or(Some(next))
    }

    /// Lists all active audio playback endpoints, with the current default device first.
    pub fn list_output_devices(&self) -> Vec<AudioOutputDevice> {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(enumerator) = cache.ensure_enumerator() else {
            return Vec::new();
        };

        let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .ok()
            .and_then(|dev| device_id(&dev));

        let Ok(collection) =
            (unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) })
        else {
            return Vec::new();
        };

        let count = unsafe { collection.GetCount() }.unwrap_or(0);
        let mut devices = Vec::with_capacity(count as usize);

        for i in 0..count {
            let Ok(device) = (unsafe { collection.Item(i) }) else {
                continue;
            };
            let Some(id) = device_id(&device) else {
                continue;
            };
            let name = device_friendly_name(&device).unwrap_or_else(|| "Audio Output".to_string());
            let is_default = default_id.as_deref() == Some(id.as_str());
            devices.push(AudioOutputDevice {
                id,
                name,
                is_default,
            });
        }

        devices.sort_by(|a, b| {
            b.is_default
                .cmp(&a.is_default)
                .then_with(|| {
                    a.name
                        .to_ascii_lowercase()
                        .cmp(&b.name.to_ascii_lowercase())
                })
                .then_with(|| a.id.cmp(&b.id))
        });

        devices
    }

    /// Switches the Windows default audio playback endpoint across Console, Multimedia,
    /// and Communications roles via `IPolicyConfig::SetDefaultEndpoint`.
    ///
    /// Returns `false` cleanly if `IPolicyConfig` is unavailable or rejects the device ID.
    pub fn set_default_output_device(&self, device_id: &str) -> bool {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return false;
        }

        let switched = unsafe { set_default_endpoint_via_policy_config(trimmed) };
        if switched {
            let mut cache = self
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            cache.invalidate_render();
        }
        switched
    }

    /// Enumerates active/inactive per-application WASAPI sessions on the default playback device.
    ///
    /// System sounds and `pid == 0` are excluded; duplicate sessions for the same PID are
    /// deduplicated (preferring active sessions) and sorted alphabetically by app name.
    pub fn list_app_sessions(&self) -> Vec<AppAudioSession> {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(session_enum) = default_render_session_enumerator(&mut cache) else {
            return Vec::new();
        };

        let count = unsafe { session_enum.GetCount() }.unwrap_or(0);
        let mut by_pid: HashMap<u32, (bool, AppAudioSession)> = HashMap::new();

        for i in 0..count {
            let Ok(ctrl) = (unsafe { session_enum.GetSession(i) }) else {
                continue;
            };
            let state = unsafe { ctrl.GetState() }.ok();
            if state == Some(AudioSessionStateExpired) {
                continue;
            }
            let is_active = state == Some(AudioSessionStateActive);

            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if unsafe { ctrl2.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            let Ok(pid) = (unsafe { ctrl2.GetProcessId() }) else {
                continue;
            };
            if pid == 0 {
                continue;
            }

            let Ok(vol_iface) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let volume = sanitize_unit(unsafe { vol_iface.GetMasterVolume() }.unwrap_or(1.0));
            let muted = unsafe { vol_iface.GetMute() }
                .map(|b| b.as_bool())
                .unwrap_or(false);

            let name = process_name_for_pid(pid)
                .or_else(|| session_display_name(&ctrl2))
                .unwrap_or_else(|| format!("App ({pid})"));

            match by_pid.get(&pid) {
                Some((existing_active, _)) if *existing_active || !is_active => {}
                _ => {
                    by_pid.insert(
                        pid,
                        (
                            is_active,
                            AppAudioSession {
                                pid,
                                name,
                                volume,
                                muted,
                            },
                        ),
                    );
                }
            }
        }

        let mut sessions: Vec<AppAudioSession> =
            by_pid.into_values().map(|(_, session)| session).collect();
        sessions.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.pid.cmp(&b.pid))
        });
        sessions
    }

    /// Sets the volume (`0.0..=1.0`) for all WASAPI sessions belonging to `pid` and unmutes them.
    pub fn set_app_volume(&self, pid: u32, volume: f32) -> bool {
        if pid == 0 {
            return false;
        }
        let clamped = sanitize_unit(volume);

        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(session_enum) = default_render_session_enumerator(&mut cache) else {
            return false;
        };

        let count = unsafe { session_enum.GetCount() }.unwrap_or(0);
        let mut updated = false;

        for i in 0..count {
            let Ok(ctrl) = (unsafe { session_enum.GetSession(i) }) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if unsafe { ctrl2.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            if unsafe { ctrl2.GetProcessId() }.ok() != Some(pid) {
                continue;
            }
            let Ok(vol_iface) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            if unsafe { vol_iface.SetMasterVolume(clamped, std::ptr::null()) }.is_ok() {
                let _ = unsafe { vol_iface.SetMute(false, std::ptr::null()) };
                updated = true;
            }
        }

        updated
    }

    /// Toggles mute for all WASAPI sessions belonging to `pid` and returns the new mute state.
    pub fn toggle_app_mute(&self, pid: u32) -> Option<bool> {
        if pid == 0 {
            return None;
        }

        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let session_enum = default_render_session_enumerator(&mut cache)?;

        let count = unsafe { session_enum.GetCount() }.unwrap_or(0);
        let mut matching: Vec<(bool, ISimpleAudioVolume)> = Vec::new();

        for i in 0..count {
            let Ok(ctrl) = (unsafe { session_enum.GetSession(i) }) else {
                continue;
            };
            let state = unsafe { ctrl.GetState() }.ok();
            if state == Some(AudioSessionStateExpired) {
                continue;
            }
            let is_active = state == Some(AudioSessionStateActive);

            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if unsafe { ctrl2.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            if unsafe { ctrl2.GetProcessId() }.ok() != Some(pid) {
                continue;
            }
            if let Ok(vol_iface) = ctrl.cast::<ISimpleAudioVolume>() {
                matching.push((is_active, vol_iface));
            }
        }

        if matching.is_empty() {
            return None;
        }

        let primary = matching
            .iter()
            .find(|(active, _)| *active)
            .unwrap_or(&matching[0]);
        let current_muted = unsafe { primary.1.GetMute() }.ok()?.as_bool();
        let next_muted = !current_muted;

        let mut any_ok = false;
        for (_, vol_iface) in &matching {
            if unsafe { vol_iface.SetMute(next_muted, std::ptr::null()) }.is_ok() {
                any_ok = true;
            }
        }

        any_ok.then_some(next_muted)
    }

    fn read_render_volume(cache: &mut AudioCache) -> Option<(f32, bool)> {
        cache.ensure_render(false);
        if let Some(v) = cache.render_volume.as_ref()
            && let (Ok(level), Ok(muted)) = unsafe { (v.GetMasterVolumeLevelScalar(), v.GetMute()) }
        {
            return Some((sanitize_unit(level), muted.as_bool()));
        }

        cache.invalidate_render();
        cache.ensure_render(true);
        let v = cache.render_volume.as_ref()?;
        let level = unsafe { v.GetMasterVolumeLevelScalar() }.ok()?;
        let muted = unsafe { v.GetMute() }.ok()?;
        Some((sanitize_unit(level), muted.as_bool()))
    }

    fn read_capture_mute(cache: &mut AudioCache) -> Option<bool> {
        cache.ensure_capture(false);
        if let Some(v) = cache.capture_volume.as_ref()
            && let Ok(muted) = unsafe { v.GetMute() }
        {
            return Some(muted.as_bool());
        }

        cache.invalidate_capture();
        cache.ensure_capture(true);
        let v = cache.capture_volume.as_ref()?;
        let muted = unsafe { v.GetMute() }.ok()?;
        Some(muted.as_bool())
    }
}

impl Drop for AudioService {
    fn drop(&mut self) {
        // Release all COM interface pointers before calling CoUninitialize.
        if let Ok(mut cache) = self.cache.lock() {
            cache.render_volume = None;
            cache.render_meter = None;
            cache.capture_volume = None;
            cache.enumerator = None;
        }
        if self.com_initialized {
            unsafe { CoUninitialize() };
        }
    }
}

/// Invokes `IMMDevice::Activate(iid, clsctx, NULL, &out)` directly through COM vtable slot 3.
///
/// `windows-rs` gates the typed `IMMDevice::Activate` wrapper behind `PROPVARIANT` features
/// (`Win32_System_Com_StructuredStorage` + `Win32_System_Variant`), while activating
/// `IAudioEndpointVolume` and `IAudioMeterInformation` always passes `NULL` activation params.
unsafe fn activate_endpoint<T: Interface>(
    device: &IMMDevice,
    clsctx: CLSCTX,
) -> windows::core::Result<T> {
    type ActivateFn = unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *const GUID,
        CLSCTX,
        *const core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> HRESULT;

    let raw = device.as_raw();
    // Standard COM layout: `*(raw as *const *const usize)` is the `IMMDevice_Vtbl` pointer,
    // where slots 0..=2 are `IUnknown` and slot 3 is `IMMDevice::Activate`.
    let vtbl = unsafe { *(raw as *const *const usize) };
    let activate: ActivateFn = unsafe { core::mem::transmute(*vtbl.add(3)) };

    let mut out = core::ptr::null_mut();
    let hr = unsafe { activate(raw, &T::IID, clsctx, core::ptr::null(), &mut out) };
    hr.ok()?;
    if out.is_null() {
        return Err(E_POINTER.into());
    }
    Ok(unsafe { T::from_raw(out) })
}

fn device_id(device: &IMMDevice) -> Option<String> {
    let pwstr = unsafe { device.GetId() }.ok()?;
    let result = unsafe { pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
    result
}

fn device_friendly_name(device: &IMMDevice) -> Option<String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    let value = unsafe { store.GetValue(&PKEY_Device_FriendlyName) }.ok()?;
    let name = value.to_string();
    let trimmed = name.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn default_render_session_enumerator(cache: &mut AudioCache) -> Option<IAudioSessionEnumerator> {
    let enumerator = cache.ensure_enumerator()?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    let manager =
        unsafe { activate_endpoint::<IAudioSessionManager2>(&device, CLSCTX_ALL) }.ok()?;
    unsafe { manager.GetSessionEnumerator() }.ok()
}

/// Invokes `IPolicyConfig::SetDefaultEndpoint` (vtable slot 13) on `CPolicyConfigClient`
/// across Console, Multimedia, and Communications roles.
unsafe fn set_default_endpoint_via_policy_config(device_id: &str) -> bool {
    type SetDefaultEndpointFn =
        unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT;

    let Ok(unk): windows::core::Result<IUnknown> =
        (unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) })
    else {
        debug!("CPolicyConfigClient CoCreateInstance unavailable");
        return false;
    };

    let mut raw_policy = core::ptr::null_mut();
    let qi_hr = unsafe { unk.query(&IID_IPOLICY_CONFIG, &mut raw_policy) };
    if qi_hr.is_err() || raw_policy.is_null() {
        debug!(?qi_hr, "IPolicyConfig QueryInterface failed");
        return false;
    }

    // Wrap raw COM pointer in `IUnknown` so `Release` is always invoked on scope exit.
    let policy = unsafe { IUnknown::from_raw(raw_policy) };
    let vtbl = unsafe { *(policy.as_raw() as *const *const usize) };
    if vtbl.is_null() {
        return false;
    }

    // Standard COM layout: slots 0..=2 are IUnknown, slots 3..=12 are IPolicyConfig methods,
    // and slot 13 is `SetDefaultEndpoint(PCWSTR wszDeviceId, ERole role)`.
    let fn_addr = unsafe { *vtbl.add(13) };
    if fn_addr == 0 {
        return false;
    }
    let set_default: SetDefaultEndpointFn = unsafe { core::mem::transmute(fn_addr) };

    let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
    let pwstr = PCWSTR(wide.as_ptr());

    let mut any_ok = false;
    for role in [eConsole, eMultimedia, eCommunications] {
        let hr = unsafe { set_default(policy.as_raw(), pwstr, role) };
        if hr.is_ok() {
            any_ok = true;
        } else {
            debug!(
                ?role,
                ?hr,
                "IPolicyConfig::SetDefaultEndpoint returned error"
            );
        }
    }
    any_ok
}

fn process_name_for_pid(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let query_ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    let _ = unsafe { CloseHandle(handle) };

    if !query_ok || len == 0 {
        return None;
    }
    let raw = String::from_utf16_lossy(&buf[..len as usize]);
    let cleaned = clean_process_name(&raw);
    (!cleaned.is_empty()).then_some(cleaned)
}

fn session_display_name(ctrl2: &IAudioSessionControl2) -> Option<String> {
    let pwstr = unsafe { ctrl2.GetDisplayName() }.ok()?;
    let raw = unsafe { pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
    let text = raw?;
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('@') {
        return None;
    }
    let cleaned = clean_process_name(trimmed);
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Converts a full Windows executable path or filename into a clean, readable mixer label.
pub(crate) fn clean_process_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let file_name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let stem = file_name
        .strip_suffix(".exe")
        .or_else(|| file_name.strip_suffix(".EXE"))
        .unwrap_or_else(|| {
            if file_name.len() > 4 && file_name[file_name.len() - 4..].eq_ignore_ascii_case(".exe")
            {
                &file_name[..file_name.len() - 4]
            } else {
                file_name
            }
        });

    let lower = stem.to_ascii_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("orpheus", "Orpheus"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("arc", "Arc"),
        ("discord", "Discord"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("vlc", "VLC"),
        ("foobar2000", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("tidal", "TIDAL"),
        ("deezer", "Deezer"),
        ("telegram", "Telegram"),
        ("whatsapp", "WhatsApp"),
        ("obs64", "OBS Studio"),
        ("steamwebhelper", "Steam"),
        ("code", "VS Code"),
        ("potplayer", "PotPlayer"),
        ("mpv", "mpv"),
    ];

    for (needle, label) in known {
        if lower == needle {
            return label.to_string();
        }
    }

    let cleaned = stem.replace(['_', '-'], " ").trim().to_string();
    let mut chars = cleaned.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn sanitize_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_non_finite_and_out_of_range_values() {
        assert_eq!(sanitize_unit(f32::NAN), 0.0);
        assert_eq!(sanitize_unit(f32::INFINITY), 0.0);
        assert_eq!(sanitize_unit(-0.5), 0.0);
        assert_eq!(sanitize_unit(1.5), 1.0);
        assert_eq!(sanitize_unit(0.42), 0.42);
    }

    #[test]
    fn cleans_process_names_from_paths_and_executables() {
        assert_eq!(
            clean_process_name(r"C:\Users\Alif\AppData\Roaming\Spotify\Spotify.exe"),
            "Spotify"
        );
        assert_eq!(
            clean_process_name(r"C:\Program Files\Orpheus\Orpheus.exe"),
            "Orpheus"
        );
        assert_eq!(
            clean_process_name(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            "Chrome"
        );
        assert_eq!(clean_process_name("Discord.EXE"), "Discord");
        assert_eq!(clean_process_name("msedge.exe"), "Edge");
        assert_eq!(clean_process_name("my_audio-player.exe"), "My audio player");
        assert_eq!(clean_process_name("   "), "");
    }

    #[test]
    fn reads_wasapi_endpoints_without_panicking() {
        let svc = AudioService::new();
        let (vol, _muted) = svc.master_volume();
        assert!((0.0..=1.0).contains(&vol));
        let peak = svc.speaker_peak();
        assert!((0.0..=1.0).contains(&peak));
        let _mic = svc.mic_muted();
    }

    #[test]
    fn lists_output_devices_and_app_sessions_without_panicking() {
        let svc = AudioService::new();

        let outputs = svc.list_output_devices();
        if let Some(first) = outputs.first() {
            assert!(!first.id.is_empty());
            assert!(!first.name.is_empty());
        }
        // Rejects empty device ID cleanly without panicking.
        assert!(!svc.set_default_output_device(""));

        let sessions = svc.list_app_sessions();
        for session in &sessions {
            assert_ne!(session.pid, 0);
            assert!(!session.name.is_empty());
            assert!((0.0..=1.0).contains(&session.volume));
        }

        // Invalid PID 0 is handled safely.
        assert!(!svc.set_app_volume(0, 0.5));
        assert_eq!(svc.toggle_app_mute(0), None);
    }
}
