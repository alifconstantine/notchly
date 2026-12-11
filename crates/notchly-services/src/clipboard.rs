//! Clean-room Windows 11 clipboard text history manager.
//!
//! Zero background threads and zero clipboard opens while unchanged:
//! [`ClipboardService::poll`] checks `GetClipboardSequenceNumber()` first and only
//! opens the clipboard when the sequence counter advances.

use std::ptr;

use notchly_core::state::{ClipboardEntry, ClipboardSnapshot};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// Win32 `CF_UNICODETEXT` clipboard format identifier.
const CF_UNICODETEXT: u32 = 13;
/// Maximum number of recent unique text snippets retained in history.
const MAX_HISTORY: usize = 12;
/// Maximum Unicode scalar characters kept in a single-line preview.
const MAX_PREVIEW_CHARS: usize = 64;

/// On-demand Windows clipboard text history service.
pub struct ClipboardService {
    items: Vec<ClipboardEntry>,
    last_seq: u32,
    next_id: u64,
}

impl Default for ClipboardService {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardService {
    /// Creates a new `ClipboardService` and seeds the current clipboard text (if any).
    pub fn new() -> Self {
        let mut svc = Self {
            items: Vec::with_capacity(MAX_HISTORY),
            last_seq: 0,
            next_id: 1,
        };
        let seq = unsafe { GetClipboardSequenceNumber() };
        if let ClipboardRead::Ok(Some(text)) = read_clipboard_unicode_text() {
            svc.record_text(text, current_local_hhmm());
        }
        svc.last_seq = seq;
        svc
    }

    /// Checks whether the Windows clipboard sequence number changed and captures new text.
    ///
    /// Performs zero `OpenClipboard` calls when the sequence number is unchanged.
    /// Returns `true` if the stored history changed.
    pub fn poll(&mut self) -> bool {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == self.last_seq {
            return false;
        }

        match read_clipboard_unicode_text() {
            ClipboardRead::Busy => false,
            ClipboardRead::Ok(None) => {
                self.last_seq = seq;
                false
            }
            ClipboardRead::Ok(Some(text)) => {
                self.last_seq = seq;
                self.record_text(text, current_local_hhmm())
            }
        }
    }

    /// Returns a cloned snapshot of the current clipboard history.
    pub fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            items: self.items.clone(),
        }
    }

    /// Copies the entry at `index` back onto the Windows clipboard as `CF_UNICODETEXT`.
    ///
    /// Updates `last_seq` immediately so the subsequent [`poll`](Self::poll) will not
    /// re-capture or duplicate the self-written snippet.
    pub fn copy_to_clipboard(&mut self, index: usize) -> bool {
        let Some(entry) = self.items.get(index) else {
            return false;
        };
        if !write_clipboard_unicode_text(&entry.text) {
            return false;
        }
        self.last_seq = unsafe { GetClipboardSequenceNumber() };
        true
    }

    /// Clears all stored clipboard history entries.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Inserts or promotes `raw_text` in the history list. Returns `true` if history changed.
    fn record_text(&mut self, raw_text: String, time_label: String) -> bool {
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            return false;
        }
        let text = trimmed.to_string();

        if let Some(existing_idx) = self.items.iter().position(|e| e.text == text) {
            if existing_idx == 0 {
                return false;
            }
            let mut existing = self.items.remove(existing_idx);
            existing.time_label = time_label;
            self.items.insert(0, existing);
            return true;
        }

        let preview = make_preview(&text, MAX_PREVIEW_CHARS);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);

        self.items.insert(
            0,
            ClipboardEntry {
                id,
                text,
                preview,
                time_label,
            },
        );
        self.items.truncate(MAX_HISTORY);
        true
    }
}

enum ClipboardRead {
    Busy,
    Ok(Option<String>),
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn read_clipboard_unicode_text() -> ClipboardRead {
    if unsafe { OpenClipboard(None) }.is_err() {
        return ClipboardRead::Busy;
    }
    let _guard = ClipboardGuard;

    let Ok(handle) = (unsafe { GetClipboardData(CF_UNICODETEXT) }) else {
        return ClipboardRead::Ok(None);
    };
    if handle.is_invalid() {
        return ClipboardRead::Ok(None);
    }

    let hglobal = HGLOBAL(handle.0);
    let byte_size = unsafe { GlobalSize(hglobal) };
    let max_units = byte_size / std::mem::size_of::<u16>();
    if max_units == 0 {
        return ClipboardRead::Ok(None);
    }

    let locked = unsafe { GlobalLock(hglobal) };
    if locked.is_null() {
        return ClipboardRead::Ok(None);
    }

    let text = unsafe {
        let slice = std::slice::from_raw_parts(locked.cast::<u16>(), max_units);
        let len = slice.iter().position(|&u| u == 0).unwrap_or(max_units);
        String::from_utf16_lossy(&slice[..len])
    };
    let _ = unsafe { GlobalUnlock(hglobal) };

    ClipboardRead::Ok(Some(text))
}

fn write_clipboard_unicode_text(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    let Ok(hmem) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }) else {
        return false;
    };

    let locked = unsafe { GlobalLock(hmem) };
    if locked.is_null() {
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return false;
    }
    unsafe {
        ptr::copy_nonoverlapping(wide.as_ptr(), locked.cast::<u16>(), wide.len());
        let _ = GlobalUnlock(hmem);
    }

    if unsafe { OpenClipboard(None) }.is_err() {
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return false;
    }
    let _guard = ClipboardGuard;

    if unsafe { EmptyClipboard() }.is_err() {
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return false;
    }

    if unsafe { SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))) }.is_err() {
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return false;
    }

    // Ownership of `hmem` has transferred to the Windows clipboard.
    true
}

fn current_local_hhmm() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

/// Builds a clean single-line preview capped at `max_chars` Unicode characters.
pub(crate) fn make_preview(text: &str, max_chars: usize) -> String {
    let mut collapsed = String::new();
    let mut prev_ws = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                collapsed.push(' ');
                prev_ws = true;
            }
        } else {
            collapsed.push(ch);
            prev_ws = false;
        }
    }

    if max_chars == 0 {
        return String::new();
    }

    let char_count = collapsed.chars().count();
    if char_count <= max_chars {
        return collapsed;
    }

    let keep = max_chars.saturating_sub(1);
    let mut out: String = collapsed.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_service() -> ClipboardService {
        ClipboardService {
            items: Vec::new(),
            last_seq: 0,
            next_id: 1,
        }
    }

    #[test]
    fn preview_collapses_whitespace_and_truncates_utf8_cleanly() {
        assert_eq!(
            make_preview("  hello\r\n\tworld   again  ", 64),
            "hello world again"
        );

        let long = "a".repeat(80);
        let preview = make_preview(&long, MAX_PREVIEW_CHARS);
        assert_eq!(preview.chars().count(), MAX_PREVIEW_CHARS);
        assert!(preview.ends_with('…'));

        // Multi-byte CJK & emoji characters truncate cleanly without splitting codepoints.
        let cjk = "日本語テスト文字列".repeat(12);
        let cjk_preview = make_preview(&cjk, 10);
        assert_eq!(cjk_preview.chars().count(), 10);
        assert!(cjk_preview.ends_with('…'));
    }

    #[test]
    fn deduplicates_promotes_and_caps_history() {
        let mut svc = empty_service();

        // Whitespace-only entries are ignored.
        assert!(!svc.record_text("   \n\t  ".into(), "09:00".into()));
        assert!(svc.snapshot().items.is_empty());

        // Inserting distinct items puts newest at index 0.
        assert!(svc.record_text("  first  ".into(), "09:01".into()));
        assert!(svc.record_text("second".into(), "09:02".into()));
        assert!(svc.record_text("third".into(), "09:03".into()));
        assert_eq!(
            svc.items
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            vec!["third", "second", "first"]
        );

        // Re-recording top item is a no-op.
        assert!(!svc.record_text("third".into(), "09:04".into()));

        // Re-recording older item moves it to the top and refreshes its timestamp.
        assert!(svc.record_text("first".into(), "09:05".into()));
        assert_eq!(
            svc.items
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "third", "second"]
        );
        assert_eq!(svc.items[0].time_label, "09:05");

        // History caps cleanly at MAX_HISTORY (12).
        for i in 0..20 {
            svc.record_text(format!("item-{i}"), "09:10".into());
        }
        assert_eq!(svc.items.len(), MAX_HISTORY);
        assert_eq!(svc.items[0].text, "item-19");

        svc.clear();
        assert!(svc.snapshot().items.is_empty());
    }
}
