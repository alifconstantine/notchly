//! Lightweight Windows live watchers for Lock Keys, Privacy Dots (Mic/Cam), and Downloads.
//!
//! - **Lock Keys**: detects `CapsLock` and `NumLock` state transitions via `GetKeyState`
//!   (seeded at startup so no spurious bubble fires on launch).
//! - **Privacy Dots (Zero Recording)**: inspects Windows `CapabilityAccessManager\ConsentStore`
//!   registry timestamps (`LastUsedTimeStart > 0 && LastUsedTimeStop == 0`) for active mic/cam
//!   consumers without ever opening an audio or camera stream.
//! - **Downloads Watcher**: lightweight directory diff of `%USERPROFILE%\Downloads` ignoring
//!   in-progress partial downloads (`.crdownload`, `.tmp`, `.part`, etc.).

use std::collections::{HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use notchly_core::{PrivacyState, SideBubbleKind};
use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, RRF_RT_REG_QWORD,
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CAPITAL, VK_NUMLOCK,
};
use windows::core::{PCWSTR, PWSTR, w};

const MICROPHONE_CONSENT_KEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"
);
const WEBCAM_CONSENT_KEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam");

/// Partial/temporary browser & downloader suffixes ignored until the download completes.
const PARTIAL_DOWNLOAD_EXTENSIONS: &[&str] = &[
    ".crdownload",
    ".tmp",
    ".part",
    ".partial",
    ".download",
    ".opdownload",
    ".filepart",
    ".!qb",
    ".bc!",
];

/// Stateful lightweight watchers polled on `ServiceTick` for transient Side Bubbles & Privacy Dots.
pub struct LiveWatchers {
    caps_lock: bool,
    num_lock: bool,
    downloads_dir: Option<PathBuf>,
    seen_downloads: HashSet<OsString>,
    pending_downloads: VecDeque<String>,
}

impl Default for LiveWatchers {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveWatchers {
    /// Initializes lock-key baselines and seeds existing Downloads filenames so startup
    /// never emits false-positive notifications.
    pub fn new() -> Self {
        let downloads_dir = resolve_downloads_dir();
        let seen_downloads = downloads_dir
            .as_deref()
            .map(scan_completed_download_names)
            .unwrap_or_default();

        Self {
            caps_lock: is_key_toggled(VK_CAPITAL),
            num_lock: is_key_toggled(VK_NUMLOCK),
            downloads_dir,
            seen_downloads,
            pending_downloads: VecDeque::new(),
        }
    }

    /// Checks Caps Lock and Num Lock toggle states, emitting a `SideBubbleKind` only on actual
    /// transitions after startup.
    pub fn poll_lock_keys(&mut self) -> Option<SideBubbleKind> {
        let cur_caps = is_key_toggled(VK_CAPITAL);
        if cur_caps != self.caps_lock {
            self.caps_lock = cur_caps;
            return Some(SideBubbleKind::CapsLock(cur_caps));
        }

        let cur_num = is_key_toggled(VK_NUMLOCK);
        if cur_num != self.num_lock {
            self.num_lock = cur_num;
            return Some(SideBubbleKind::NumLock(cur_num));
        }

        None
    }

    /// Inspects Windows `CapabilityAccessManager\ConsentStore` for currently active microphone
    /// and webcam apps (`LastUsedTimeStop == 0 && LastUsedTimeStart > 0`).
    ///
    /// Never opens or records any microphone/camera hardware stream.
    pub fn poll_privacy(&mut self) -> PrivacyState {
        PrivacyState {
            mic_app: find_active_consent_app(MICROPHONE_CONSENT_KEY),
            cam_app: find_active_consent_app(WEBCAM_CONSENT_KEY),
        }
    }

    /// Scans `%USERPROFILE%\Downloads` for newly completed files (ignoring `.crdownload`,
    /// `.tmp`, `.part`, etc.) and returns one newly completed filename per call if available.
    pub fn poll_downloads(&mut self) -> Option<String> {
        if let Some(dir) = self.downloads_dir.as_deref() {
            let current = scan_completed_download_names(dir);

            // Detect newly completed files not previously seen.
            let mut newly_added: Vec<String> = current
                .iter()
                .filter(|name| !self.seen_downloads.contains(*name))
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            newly_added.sort();
            for name in newly_added {
                self.pending_downloads.push_back(name);
            }

            // Replace baseline with current set so deleted+re-downloaded files re-trigger cleanly.
            self.seen_downloads = current;
        }

        self.pending_downloads.pop_front()
    }
}

// ---------------------------------------------------------------------------
// Lock Keys
// ---------------------------------------------------------------------------

fn is_key_toggled(vk: VIRTUAL_KEY) -> bool {
    (unsafe { GetKeyState(vk.0 as i32) } & 1) != 0
}

// ---------------------------------------------------------------------------
// Privacy Dots (Windows CapabilityAccessManager ConsentStore)
// ---------------------------------------------------------------------------

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn open_subkey_read(parent: HKEY, subkey: PCWSTR) -> Option<RegKeyGuard> {
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            parent,
            subkey,
            Some(0),
            KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status.is_ok() {
        Some(RegKeyGuard(hkey))
    } else {
        None
    }
}

fn read_qword_value(hkey: HKEY, value_name: PCWSTR) -> Option<u64> {
    let mut val: u64 = 0;
    let mut size = std::mem::size_of::<u64>() as u32;
    let status = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            value_name,
            RRF_RT_REG_QWORD,
            None,
            Some((&mut val as *mut u64).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() { Some(val) } else { None }
}

fn enum_subkey_names(hkey: HKEY) -> Vec<String> {
    let mut names = Vec::new();
    let mut buf = [0u16; 512];
    let mut index = 0u32;

    loop {
        let mut len = buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status.is_ok() {
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        index += 1;
    }

    names
}

fn find_active_consent_app(root_path: PCWSTR) -> Option<String> {
    let root = open_subkey_read(HKEY_CURRENT_USER, root_path)?;
    let mut best: Option<(u64, String)> = None;

    for subkey in enum_subkey_names(root.0) {
        if subkey.eq_ignore_ascii_case("NonPackaged") {
            let mut wide: Vec<u16> = subkey.encode_utf16().collect();
            wide.push(0);
            if let Some(np_key) = open_subkey_read(root.0, PCWSTR(wide.as_ptr())) {
                inspect_consent_children(np_key.0, &mut best);
            }
            continue;
        }
        check_single_consent_subkey(root.0, &subkey, &mut best);
    }

    best.map(|(_, app)| app)
}

fn inspect_consent_children(parent: HKEY, best: &mut Option<(u64, String)>) {
    for subkey in enum_subkey_names(parent) {
        check_single_consent_subkey(parent, &subkey, best);
    }
}

fn check_single_consent_subkey(parent: HKEY, subkey: &str, best: &mut Option<(u64, String)>) {
    let mut wide: Vec<u16> = subkey.encode_utf16().collect();
    wide.push(0);
    let Some(child) = open_subkey_read(parent, PCWSTR(wide.as_ptr())) else {
        return;
    };

    let start = read_qword_value(child.0, w!("LastUsedTimeStart")).unwrap_or(0);
    let stop = read_qword_value(child.0, w!("LastUsedTimeStop")).unwrap_or(1);

    if start > 0 && stop == 0 {
        let should_replace = best
            .as_ref()
            .is_none_or(|(best_start, _)| start > *best_start);
        if should_replace {
            let cleaned = clean_consent_app_name(subkey);
            if !cleaned.is_empty() {
                *best = Some((start, cleaned));
            }
        }
    }
}

/// Cleans a Windows `ConsentStore` subkey (either a `#`-delimited Win32 executable path under
/// `NonPackaged` or an MSIX/UWP Package Family Name) into a concise user-facing app name.
pub(crate) fn clean_consent_app_name(raw_key: &str) -> String {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // Win32 NonPackaged paths encode path separators as `#` (e.g. `C:#Users#...#Discord.exe`).
    let candidate = if trimmed.contains('#') || trimmed.contains('\\') || trimmed.contains('/') {
        let tail = trimmed
            .rsplit(['#', '\\', '/'])
            .find(|seg| !seg.is_empty())
            .unwrap_or(trimmed);
        strip_exe_suffix(tail)
    } else {
        // Packaged / UWP names look like `Microsoft.WindowsCamera_8wekyb3d8bbwe`.
        let without_pfn_hash = trimmed.split('_').next().unwrap_or(trimmed);
        let without_exe = strip_exe_suffix(without_pfn_hash);
        without_exe
            .rsplit('.')
            .find(|seg| !seg.is_empty())
            .unwrap_or(without_exe)
    };

    let lower = candidate.to_ascii_lowercase();
    match lower.as_str() {
        "chrome" => "Chrome".to_string(),
        "msedge" => "Edge".to_string(),
        "firefox" => "Firefox".to_string(),
        "brave" => "Brave".to_string(),
        "opera" => "Opera".to_string(),
        "vivaldi" => "Vivaldi".to_string(),
        "discord" | "discordptb" | "discordcanary" => "Discord".to_string(),
        "zoom" | "cphost" => "Zoom".to_string(),
        "teams" | "ms-teams" | "msteams" => "Teams".to_string(),
        "slack" => "Slack".to_string(),
        "obs64" | "obs32" => "OBS".to_string(),
        "windowscamera" => "Camera".to_string(),
        "soundrecorder" => "Recorder".to_string(),
        "code" => "VS Code".to_string(),
        "whatsapp" => "WhatsApp".to_string(),
        "telegram" => "Telegram".to_string(),
        _ => capitalize_first(candidate),
    }
}

fn strip_exe_suffix(name: &str) -> &str {
    if name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

fn capitalize_first(input: &str) -> String {
    let mut chars = input.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(input.len());
    out.extend(first.to_uppercase());
    out.push_str(chars.as_str());
    out
}

// ---------------------------------------------------------------------------
// Downloads Watcher
// ---------------------------------------------------------------------------

fn resolve_downloads_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    let dir = PathBuf::from(home).join("Downloads");
    dir.is_dir().then_some(dir)
}

fn scan_completed_download_names(dir: &Path) -> HashSet<OsString> {
    let mut out = HashSet::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if is_ignored_download_name(&name_str) {
            continue;
        }
        if entry.file_type().is_ok_and(|ft| ft.is_file()) {
            out.insert(name);
        }
    }
    out
}

/// Returns `true` for hidden/system files and partial in-progress browser downloads.
pub(crate) fn is_ignored_download_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.starts_with('~')
        || trimmed.eq_ignore_ascii_case("desktop.ini")
        || trimmed.eq_ignore_ascii_case("thumbs.db")
    {
        return true;
    }

    let lower = trimmed.to_ascii_lowercase();
    PARTIAL_DOWNLOAD_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_consent_store_subkey_names() {
        assert_eq!(
            clean_consent_app_name(r"C:#Program Files#Google#Chrome#Application#chrome.exe"),
            "Chrome"
        );
        assert_eq!(
            clean_consent_app_name(r"C:#Users#alex#AppData#Local#Discord#app-1.0.9163#Discord.exe"),
            "Discord"
        );
        assert_eq!(
            clean_consent_app_name(r"C:#Users#alex#AppData#Roaming#Zoom#bin#Zoom.exe"),
            "Zoom"
        );
        assert_eq!(
            clean_consent_app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"),
            "Camera"
        );
        assert_eq!(
            clean_consent_app_name("Microsoft.Teams_8wekyb3d8bbwe"),
            "Teams"
        );
        assert_eq!(
            clean_consent_app_name(r"C:#Tools#obs-studio#bin#64bit#obs64.exe"),
            "OBS"
        );
        assert_eq!(clean_consent_app_name("audacity.exe"), "Audacity");
    }

    #[test]
    fn filters_partial_download_extensions() {
        assert!(is_ignored_download_name("installer.exe.crdownload"));
        assert!(is_ignored_download_name("VIDEO.MP4.CRDOWNLOAD"));
        assert!(is_ignored_download_name("archive.zip.part"));
        assert!(is_ignored_download_name("Unconfirmed 12345.tmp"));
        assert!(is_ignored_download_name("movie.mkv.partial"));
        assert!(is_ignored_download_name("desktop.ini"));
        assert!(is_ignored_download_name(".hidden_temp"));
        assert!(is_ignored_download_name("~$document.docx"));

        assert!(!is_ignored_download_name("Notchly-Setup.msi"));
        assert!(!is_ignored_download_name("photo.png"));
        assert!(!is_ignored_download_name("report.part1.pdf"));
        assert!(!is_ignored_download_name("archive.tar.gz"));
    }

    #[test]
    fn live_watchers_polls_cleanly_without_panicking() {
        let mut watchers = LiveWatchers::new();
        // Should not emit a spurious lock-key bubble on startup when keys haven't toggled.
        assert_eq!(watchers.poll_lock_keys(), None);
        let _privacy = watchers.poll_privacy();
        let _download = watchers.poll_downloads();
    }
}
