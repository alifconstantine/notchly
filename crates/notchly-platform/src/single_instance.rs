//! Clean-room Win32 Named Mutex single-instance guard (`Local\NotchlySingleInstance`).

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

/// RAII handle guaranteeing only one interactive `notchly.exe` instance runs per user session.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// Acquires the per-session named mutex. Returns `None` if another instance already holds it.
    pub fn acquire() -> Option<Self> {
        let handle =
            unsafe { CreateMutexW(None, false, w!("Local\\NotchlySingleInstance")) }.ok()?;
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already {
            let _ = unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self { handle })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}
