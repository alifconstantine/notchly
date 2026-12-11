//! Zero-network local Windows Named Pipe IPC (`\\.\pipe\Notchly.Settings`) between the
//! 24/7 native Rust Notchly daemon and the on-demand WebView2 Settings child process.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use notchly_core::{SETTINGS_PIPE_NAME, SettingsRequest, SettingsResponse};
use tracing::{debug, warn};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM,
    WPARAM,
};
use windows::Win32::Storage::FileSystem::{
    FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::PCWSTR;

/// Pending request from the Settings child process awaiting a response from the main UI thread.
pub struct PendingIpcRequest {
    pub request: SettingsRequest,
    reply_tx: mpsc::SyncSender<SettingsResponse>,
}

impl PendingIpcRequest {
    pub fn respond(self, response: SettingsResponse) {
        let _ = self.reply_tx.send(response);
    }
}

/// Event-driven Named Pipe server (blocks in kernel `ConnectNamedPipe` at 0% CPU when Settings is closed).
pub struct SettingsPipeServer {
    queue: Arc<Mutex<VecDeque<PendingIpcRequest>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl SettingsPipeServer {
    /// Starts the local Named Pipe listener and notifies `notify_hwnd` via `notify_msg` on each request.
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let q_clone = Arc::clone(&queue);
        let stop_clone = Arc::clone(&stop);

        let worker = thread::Builder::new()
            .name("notchly-ipc".to_string())
            .spawn(move || pipe_server_loop(notify_hwnd, notify_msg, q_clone, stop_clone))
            .ok();

        Self {
            queue,
            stop,
            worker,
        }
    }

    /// Pops the next queued IPC request on the main UI thread.
    pub fn try_pop(&self) -> Option<PendingIpcRequest> {
        self.queue.lock().ok()?.pop_front()
    }
}

impl Drop for SettingsPipeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Poke the blocking ConnectNamedPipe once so the listener thread exits cleanly.
        let _ = OpenOptions::new()
            .read(true)
            .write(true)
            .open(SETTINGS_PIPE_NAME);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn pipe_server_loop(
    notify_hwnd: isize,
    notify_msg: u32,
    queue: Arc<Mutex<VecDeque<PendingIpcRequest>>>,
    stop: Arc<AtomicBool>,
) {
    let pipe_wide: Vec<u16> = SETTINGS_PIPE_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    while !stop.load(Ordering::Relaxed) {
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(pipe_wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                None,
            )
        };
        if pipe == INVALID_HANDLE_VALUE || pipe.is_invalid() {
            warn!("Failed to create Notchly settings named pipe");
            thread::sleep(Duration::from_millis(500));
            continue;
        }

        let connected = match unsafe { ConnectNamedPipe(pipe, None) } {
            Ok(()) => true,
            Err(_) => (unsafe { GetLastError() }) == ERROR_PIPE_CONNECTED,
        };

        if stop.load(Ordering::Relaxed) {
            unsafe {
                let _ = DisconnectNamedPipe(pipe);
                let _ = CloseHandle(pipe);
            }
            break;
        }

        if connected {
            handle_pipe_client(pipe, notify_hwnd, notify_msg, &queue);
        }

        unsafe {
            let _ = FlushFileBuffers(pipe);
            let _ = DisconnectNamedPipe(pipe);
            let _ = CloseHandle(pipe);
        }
    }
}

fn handle_pipe_client(
    pipe: HANDLE,
    notify_hwnd: isize,
    notify_msg: u32,
    queue: &Arc<Mutex<VecDeque<PendingIpcRequest>>>,
) {
    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let ok = unsafe { ReadFile(pipe, Some(&mut chunk), Some(&mut read), None) }.is_ok();
        if !ok || read == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..read as usize]);
        if raw.contains(&b'\n') || raw.len() >= 256 * 1024 {
            break;
        }
    }

    let line = String::from_utf8_lossy(&raw);
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }

    let response = match serde_json::from_str::<SettingsRequest>(trimmed) {
        Ok(request) => {
            let (tx, rx) = mpsc::sync_channel(1);
            if let Ok(mut guard) = queue.lock() {
                guard.push_back(PendingIpcRequest {
                    request,
                    reply_tx: tx,
                });
            }
            let hwnd = HWND(notify_hwnd as *mut c_void);
            let _ = unsafe { PostMessageW(Some(hwnd), notify_msg, WPARAM(0), LPARAM(0)) };
            match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(resp) => resp,
                Err(_) => SettingsResponse::Error("Notchly daemon timed out".into()),
            }
        }
        Err(e) => {
            debug!(error = %e, "Invalid JSON-RPC request on Settings pipe");
            SettingsResponse::Error(format!("Invalid request: {e}"))
        }
    };

    if let Ok(mut bytes) = serde_json::to_vec(&response) {
        bytes.push(b'\n');
        let mut written = 0u32;
        let _ = unsafe { WriteFile(pipe, Some(&bytes), Some(&mut written), None) };
    }
}

/// Client helper called by the on-demand WebView2 Settings process to talk to the live Notchly daemon.
pub fn send_settings_request(req: &SettingsRequest) -> Result<SettingsResponse, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(SETTINGS_PIPE_NAME)
        .map_err(|e| format!("Notchly daemon is not running ({e})"))?;

    let mut payload = serde_json::to_vec(req).map_err(|e| format!("Serialize error: {e}"))?;
    payload.push(b'\n');
    file.write_all(&payload)
        .map_err(|e| format!("IPC write failed: {e}"))?;
    file.flush().map_err(|e| format!("IPC flush failed: {e}"))?;

    let mut reader = BufReader::new(file);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("IPC read failed: {e}"))?;
    serde_json::from_str::<SettingsResponse>(line.trim())
        .map_err(|e| format!("IPC response parse failed: {e}"))
}
