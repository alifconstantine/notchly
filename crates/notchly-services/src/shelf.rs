//! Clean-room File Shelf manager for temporarily parking files and folders in Notchly.

use std::path::{Path, PathBuf};

use notchly_core::state::{ShelfItem, ShelfSnapshot};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

/// Maximum number of temporarily parked items kept on the shelf.
const MAX_SHELF_ITEMS: usize = 12;

/// In-memory File Shelf manager supporting drag-and-drop parking, deduplication, and Shell launch.
pub struct ShelfService {
    items: Vec<ShelfItem>,
}

impl Default for ShelfService {
    fn default() -> Self {
        Self::new()
    }
}

impl ShelfService {
    /// Creates an empty `ShelfService`.
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(MAX_SHELF_ITEMS),
        }
    }

    /// Adds one or more filesystem paths to the shelf, deduplicating by path (case-insensitive)
    /// and capping total stored items at 12. Returns `true` if the shelf changed.
    pub fn add_paths(&mut self, paths: &[PathBuf]) -> bool {
        let mut changed = false;

        for path in paths {
            let path_str = path.to_string_lossy().trim().to_string();
            if path_str.is_empty() {
                continue;
            }
            if self
                .items
                .iter()
                .any(|existing| existing.path.eq_ignore_ascii_case(&path_str))
            {
                continue;
            }

            let item = build_shelf_item(path, path_str);
            if self.items.len() >= MAX_SHELF_ITEMS {
                self.items.remove(0);
            }
            self.items.push(item);
            changed = true;
        }

        changed
    }

    /// Opens the parked file or folder at `index` via Windows `ShellExecuteW("open")`.
    pub fn open_item(&self, index: usize) -> bool {
        let Some(item) = self.items.get(index) else {
            return false;
        };

        let wide_path: Vec<u16> = item.path.encode_utf16().chain(std::iter::once(0)).collect();

        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide_path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        (result.0 as isize) > 32
    }

    /// Removes the shelf item at `index`, returning `true` if an item was removed.
    pub fn remove_item(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.items.remove(index);
        true
    }

    /// Clears all parked items from the shelf.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Returns a cloned snapshot of the current shelf items.
    pub fn snapshot(&self) -> ShelfSnapshot {
        ShelfSnapshot {
            items: self.items.clone(),
        }
    }
}

fn build_shelf_item(path: &Path, path_str: String) -> ShelfItem {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path_str.clone());

    let metadata = std::fs::metadata(path).ok();
    let is_dir = metadata.as_ref().is_some_and(|m| m.is_dir());

    let (ext, size_label) = if is_dir {
        ("DIR".to_string(), "Folder".to_string())
    } else {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_uppercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| "FILE".to_string());
        let size_label = metadata
            .map(|m| format_file_size(m.len()))
            .unwrap_or_else(|| "--".to_string());
        (ext, size_label)
    };

    ShelfItem {
        path: path_str,
        name,
        ext,
        size_label,
    }
}

/// Formats a byte count into a compact human-readable label such as `"512 B"`, `"48 KB"`,
/// `"2.4 MB"`, or `"1.5 GB"`.
pub(crate) fn format_file_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TIB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;

    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MIB {
        format!("{} KB", (b / KIB).round() as u64)
    } else if b < GIB {
        format!("{:.1} MB", b / MIB)
    } else if b < TIB {
        format!("{:.1} GB", b / GIB)
    } else {
        format!("{:.1} TB", b / TIB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_human_readable_file_sizes() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1024), "1 KB");
        assert_eq!(format_file_size(48 * 1024), "48 KB");
        assert_eq!(format_file_size(2_516_582), "2.4 MB");
        assert_eq!(format_file_size(1_610_612_736), "1.5 GB");
    }

    #[test]
    fn adds_deduplicates_caps_and_removes_items() {
        let mut shelf = ShelfService::new();

        let p1 = PathBuf::from(r"C:\Temp\report.pdf");
        let p2 = PathBuf::from(r"C:\Temp\notes.txt");
        let p1_dup = PathBuf::from(r"c:\temp\REPORT.PDF");

        assert!(shelf.add_paths(&[p1.clone(), p2.clone()]));
        assert_eq!(shelf.snapshot().items.len(), 2);
        assert_eq!(shelf.snapshot().items[0].name, "report.pdf");
        assert_eq!(shelf.snapshot().items[0].ext, "PDF");
        assert_eq!(shelf.snapshot().items[1].ext, "TXT");

        // Case-insensitive duplicate is ignored.
        assert!(!shelf.add_paths(&[p1_dup]));
        assert_eq!(shelf.snapshot().items.len(), 2);

        // Removing an existing index succeeds; out-of-bounds returns false.
        assert!(shelf.remove_item(0));
        assert_eq!(shelf.snapshot().items.len(), 1);
        assert_eq!(shelf.snapshot().items[0].name, "notes.txt");
        assert!(!shelf.remove_item(5));

        // Capping at MAX_SHELF_ITEMS drops oldest entries cleanly.
        let batch: Vec<PathBuf> = (0..15)
            .map(|i| PathBuf::from(format!(r"C:\Temp\file_{i}.png")))
            .collect();
        assert!(shelf.add_paths(&batch));
        assert_eq!(shelf.snapshot().items.len(), MAX_SHELF_ITEMS);
        assert_eq!(
            shelf.snapshot().items[MAX_SHELF_ITEMS - 1].name,
            "file_14.png"
        );

        shelf.clear();
        assert!(shelf.snapshot().items.is_empty());
    }

    #[test]
    fn detects_real_directory_metadata() {
        let mut shelf = ShelfService::new();
        let dir = std::env::temp_dir();
        assert!(shelf.add_paths(std::slice::from_ref(&dir)));
        let snap = shelf.snapshot();
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].ext, "DIR");
        assert_eq!(snap.items[0].size_label, "Folder");
    }
}
