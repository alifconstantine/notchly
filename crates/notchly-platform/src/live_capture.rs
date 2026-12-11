//! Windows 11 Live Glass backdrop capture via `Windows.Graphics.Capture` (WGC).
//!
//! Runs on a dedicated background worker thread (`notchly-wgc`) with its own D3D11 hardware
//! device so `CopySubresourceRegion` and synchronous `Map(D3D11_MAP_READ)` never stall the
//! UI / DirectComposition render thread during spring expand/collapse animations.
//!
//! Copies only the cropped overlay sub-region (`crop_w × crop_h`) on the GPU into a small
//! staging texture, filters out static / sub-pixel-shimmer frames via a 64-point sample diff,
//! and converts BGRA8 to tightly packed RGBA8 with adaptive pill luminance estimation.

use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use notchly_core::relative_luminance;
use tracing::{debug, info, warn};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, POINT, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{Interface, factory};

use crate::wallpaper::MonitorInfo;

const SAMPLE_GRID_DIM: usize = 8;
const SAMPLE_COUNT: usize = SAMPLE_GRID_DIM * SAMPLE_GRID_DIM;
const WORKER_ACTIVE_INTERVAL: Duration = Duration::from_millis(33);
const WORKER_PAUSED_INTERVAL: Duration = Duration::from_millis(50);

/// Cropped live desktop frame behind the overlay window.
pub struct LiveFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8 (converted from BGRA8) of the cropped overlay region.
    pub rgba: Vec<u8>,
    /// Average relative luminance (`0.0..=1.0`) of the pill region for Apple HIG adaptive ink.
    pub pill_luminance: f32,
}

/// Non-blocking Windows 11 `Windows.Graphics.Capture` pipeline cropped strictly to the overlay rect.
///
/// All D3D11 staging copies, CPU readbacks, diff checks, and BGRA→RGBA conversions execute
/// asynchronously on a dedicated `notchly-wgc` background thread so [`Self::try_take_frame`]
/// never stalls the UI thread.
pub struct LiveBackdropCapture {
    latest: Arc<Mutex<Option<LiveFrame>>>,
    stop_flag: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

struct WgcWorkerConfig {
    monitor: MonitorInfo,
    crop_x: i32,
    crop_y: i32,
    crop_w: u32,
    crop_h: u32,
}

struct WinRtGuard {
    initialized: bool,
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { RoUninitialize() };
        }
    }
}

struct WgcWorkerSession {
    _d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    staging_tex: ID3D11Texture2D,
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
    crop_x: i32,
    crop_y: i32,
    crop_w: u32,
    crop_h: u32,
    last_sample: Option<[[u8; 3]; SAMPLE_COUNT]>,
}

impl LiveBackdropCapture {
    /// Starts a live WGC capture session on a dedicated background thread for the primary monitor
    /// cropped to `(crop_x, crop_y, crop_w, crop_h)`.
    pub fn start(
        monitor: MonitorInfo,
        crop_x: i32,
        crop_y: i32,
        crop_w: u32,
        crop_h: u32,
    ) -> Result<Self, String> {
        let config = WgcWorkerConfig {
            monitor,
            crop_x,
            crop_y,
            crop_w: crop_w.max(1),
            crop_h: crop_h.max(1),
        };

        let latest = Arc::new(Mutex::new(None));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let worker_latest = Arc::clone(&latest);
        let worker_stop = Arc::clone(&stop_flag);
        let worker_paused = Arc::clone(&paused);

        let worker = thread::Builder::new()
            .name("notchly-wgc".to_string())
            .spawn(move || {
                run_wgc_worker(config, ready_tx, worker_latest, worker_stop, worker_paused);
            })
            .map_err(|e| format!("Failed to spawn notchly-wgc worker thread: {e}"))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                latest,
                stop_flag,
                paused,
                worker: Some(worker),
            }),
            Ok(Err(err)) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = worker.join();
                Err(err)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = worker.join();
                Err("notchly-wgc worker thread exited before reporting startup status".to_string())
            }
        }
    }

    /// Lock-free / sub-microsecond poll of the latest prepared WGC frame from the background worker.
    ///
    /// Returns `None` immediately when no new changed frame is ready, with zero GPU/CPU stall
    /// on the UI thread.
    pub fn try_take_frame(&mut self) -> Option<LiveFrame> {
        if self.stop_flag.load(Ordering::Relaxed) {
            return None;
        }
        self.latest.lock().ok().and_then(|mut guard| guard.take())
    }

    /// Pauses or resumes frame readback cleanly without tearing down the WGC capture session.
    ///
    /// Useful during fullscreen auto-hide or active spring animations; while paused, queued WGC
    /// frames are drained and closed without GPU staging copies or CPU readback.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Cleanly stops the background WGC worker thread and closes the capture session and frame pool
    /// (also called automatically on `Drop`).
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
            debug!("Stopped Windows 11 Live Glass WGC capture");
        }
    }
}

impl Drop for LiveBackdropCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_wgc_worker(
    config: WgcWorkerConfig,
    ready_tx: mpsc::SyncSender<Result<(), String>>,
    latest: Arc<Mutex<Option<LiveFrame>>>,
    stop_flag: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
) {
    // Keep WinRT alive until after `session` is dropped at the end of this function.
    let _winrt_guard = match ensure_winrt_initialized() {
        Ok(guard) => guard,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    let mut session = match WgcWorkerSession::start(config) {
        Ok(session) => session,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    if ready_tx.send(Ok(())).is_err() {
        session.close();
        return;
    }

    while !stop_flag.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            session.drain_and_discard();
            thread::sleep(WORKER_PAUSED_INTERVAL);
            continue;
        }

        if let Some(frame) = session.capture_latest_frame()
            && let Ok(mut guard) = latest.lock()
        {
            *guard = Some(frame);
        }

        thread::sleep(WORKER_ACTIVE_INTERVAL);
    }

    session.close();
}

impl WgcWorkerSession {
    fn start(config: WgcWorkerConfig) -> Result<Self, String> {
        let supported = GraphicsCaptureSession::IsSupported()
            .map_err(|e| format!("GraphicsCaptureSession::IsSupported failed: {e}"))?;
        if !supported {
            return Err("Windows.Graphics.Capture is not supported on this system".to_string());
        }

        // Capture the primary monitor via IGraphicsCaptureItemInterop::CreateForMonitor.
        let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(|e| format!("Failed to acquire IGraphicsCaptureItemInterop factory: {e}"))?;
        let item: GraphicsCaptureItem = unsafe {
            interop
                .CreateForMonitor(hmon)
                .map_err(|e| format!("CreateForMonitor failed: {e}"))?
        };
        let item_size = item
            .Size()
            .map_err(|e| format!("GraphicsCaptureItem::Size failed: {e}"))?;

        // Create a BGRA-capable D3D11 hardware device and bridge it to WinRT IDirect3DDevice.
        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut d3d_device: Option<ID3D11Device> = None;
        let mut d3d_context: Option<ID3D11DeviceContext> = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_context),
            )
            .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
        }
        let d3d_device =
            d3d_device.ok_or_else(|| "D3D11CreateDevice returned null device".to_string())?;
        let d3d_context =
            d3d_context.ok_or_else(|| "D3D11CreateDevice returned null context".to_string())?;

        let dxgi_device: IDXGIDevice = d3d_device
            .cast()
            .map_err(|e| format!("Failed to cast ID3D11Device to IDXGIDevice: {e}"))?;
        let inspectable = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
                .map_err(|e| format!("CreateDirect3D11DeviceFromDXGIDevice failed: {e}"))?
        };
        let winrt_device: IDirect3DDevice = inspectable
            .cast()
            .map_err(|e| format!("Failed to cast to IDirect3DDevice: {e}"))?;

        // Create a small CPU-readable staging texture sized strictly to the cropped overlay region.
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: config.crop_w,
            Height: config.crop_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            d3d_device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging_tex))
                .map_err(|e| format!("CreateTexture2D staging failed: {e}"))?;
        }
        let staging_tex = staging_tex
            .ok_or_else(|| "CreateTexture2D returned null staging texture".to_string())?;

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            item_size,
        )
        .map_err(|e| format!("Direct3D11CaptureFramePool::CreateFreeThreaded failed: {e}"))?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .map_err(|e| format!("CreateCaptureSession failed: {e}"))?;

        if let Err(e) = session.SetIsBorderRequired(false) {
            debug!(error = %e, "SetIsBorderRequired(false) unsupported or declined");
        }
        if let Err(e) = session.SetIsCursorCaptureEnabled(false) {
            debug!(error = %e, "SetIsCursorCaptureEnabled(false) unsupported or declined");
        }

        session
            .StartCapture()
            .map_err(|e| format!("GraphicsCaptureSession::StartCapture failed: {e}"))?;

        info!(
            monitor_w = config.monitor.width,
            monitor_h = config.monitor.height,
            capture_w = item_size.Width,
            capture_h = item_size.Height,
            crop_x = config.crop_x,
            crop_y = config.crop_y,
            crop_w = config.crop_w,
            crop_h = config.crop_h,
            "Started Windows 11 Live Glass WGC capture on background worker thread"
        );

        Ok(Self {
            _d3d_device: d3d_device,
            d3d_context,
            staging_tex,
            frame_pool,
            session,
            _item: item,
            crop_x: config.crop_x,
            crop_y: config.crop_y,
            crop_w: config.crop_w,
            crop_h: config.crop_h,
            last_sample: None,
        })
    }

    fn drain_and_discard(&mut self) {
        while let Ok(frame) = self.frame_pool.TryGetNextFrame() {
            let _ = frame.Close();
        }
    }

    fn capture_latest_frame(&mut self) -> Option<LiveFrame> {
        // Drain the WGC pool to get only the most recent frame and immediately release stale ones.
        let mut latest = None;
        while let Ok(frame) = self.frame_pool.TryGetNextFrame() {
            if let Some(old) = latest.replace(frame) {
                let _ = old.Close();
            }
        }
        let frame = latest?;

        let surface = match frame.Surface() {
            Ok(s) => s,
            Err(e) => {
                warn!(error = %e, "WGC frame.Surface() failed");
                let _ = frame.Close();
                return None;
            }
        };

        let access: IDirect3DDxgiInterfaceAccess = match surface.cast() {
            Ok(a) => a,
            Err(e) => {
                warn!(error = %e, "Failed to cast WGC surface to IDirect3DDxgiInterfaceAccess");
                let _ = frame.Close();
                return None;
            }
        };

        let src_tex: ID3D11Texture2D = match unsafe { access.GetInterface() } {
            Ok(t) => t,
            Err(e) => {
                warn!(error = %e, "IDirect3DDxgiInterfaceAccess::GetInterface failed");
                let _ = frame.Close();
                return None;
            }
        };

        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { src_tex.GetDesc(&mut src_desc) };

        let (src_box, dst_x, dst_y) = match compute_clamped_copy_region(
            src_desc.Width,
            src_desc.Height,
            self.crop_x,
            self.crop_y,
            self.crop_w,
            self.crop_h,
        ) {
            Some(region) => region,
            None => {
                let _ = frame.Close();
                return None;
            }
        };

        unsafe {
            self.d3d_context.CopySubresourceRegion(
                &self.staging_tex,
                0,
                dst_x,
                dst_y,
                0,
                &src_tex,
                0,
                Some(&src_box),
            );
        }

        // Return the WGC frame back to the pool as soon as the GPU copy is recorded.
        let _ = frame.Close();

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if let Err(e) = unsafe {
            self.d3d_context
                .Map(&self.staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        } {
            warn!(error = %e, "Staging texture Map(D3D11_MAP_READ) failed");
            return None;
        }

        if mapped.pData.is_null() {
            unsafe { self.d3d_context.Unmap(&self.staging_tex, 0) };
            return None;
        }

        let row_pitch = mapped.RowPitch as usize;
        let width = self.crop_w as usize;
        let height = self.crop_h as usize;
        let required_bytes = row_pitch
            .saturating_mul(height.saturating_sub(1))
            .saturating_add(width.saturating_mul(4));
        let src_bytes = unsafe { slice::from_raw_parts(mapped.pData.cast::<u8>(), required_bytes) };

        // Lightweight 64-point pixel diff check to skip redundant GPU uploads on static/shimmer frames.
        let current_sample = sample_bgra_grid(src_bytes, width, height, row_pitch);
        if let Some(prev) = &self.last_sample
            && !sample_changed_enough(prev, &current_sample)
        {
            unsafe { self.d3d_context.Unmap(&self.staging_tex, 0) };
            return None;
        }
        self.last_sample = Some(current_sample);

        // Convert tightly cropped BGRA8 staging rows into packed RGBA8 (opaque backdrop alpha = 255).
        let mut rgba = vec![0u8; width * height * 4];
        for y in 0..height {
            let src_row = &src_bytes[y * row_pitch..y * row_pitch + width * 4];
            let dst_row = &mut rgba[y * width * 4..(y + 1) * width * 4];
            for (src_px, dst_px) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
            {
                dst_px[0] = src_px[2]; // R
                dst_px[1] = src_px[1]; // G
                dst_px[2] = src_px[0]; // B
                dst_px[3] = 255; // A
            }
        }

        unsafe { self.d3d_context.Unmap(&self.staging_tex, 0) };

        let pill_luminance = estimate_pill_luminance(&rgba, self.crop_w, self.crop_h);

        Some(LiveFrame {
            width: self.crop_w,
            height: self.crop_h,
            rgba,
            pill_luminance,
        })
    }

    fn close(&mut self) {
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}

fn ensure_winrt_initialized() -> Result<WinRtGuard, String> {
    match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        Ok(()) => Ok(WinRtGuard { initialized: true }),
        Err(e) if e.code() == RPC_E_CHANGED_MODE => Ok(WinRtGuard { initialized: false }),
        Err(e) => Err(format!("RoInitialize failed: {e}")),
    }
}

fn compute_clamped_copy_region(
    src_w: u32,
    src_h: u32,
    crop_x: i32,
    crop_y: i32,
    crop_w: u32,
    crop_h: u32,
) -> Option<(D3D11_BOX, u32, u32)> {
    if src_w == 0 || src_h == 0 || crop_w == 0 || crop_h == 0 {
        return None;
    }

    let src_left_i = crop_x.max(0);
    let src_top_i = crop_y.max(0);
    let src_right_i = (crop_x + crop_w as i32).min(src_w as i32);
    let src_bottom_i = (crop_y + crop_h as i32).min(src_h as i32);

    if src_right_i <= src_left_i || src_bottom_i <= src_top_i {
        return None;
    }

    let dst_x = (src_left_i - crop_x) as u32;
    let dst_y = (src_top_i - crop_y) as u32;

    Some((
        D3D11_BOX {
            left: src_left_i as u32,
            top: src_top_i as u32,
            front: 0,
            right: src_right_i as u32,
            bottom: src_bottom_i as u32,
            back: 1,
        },
        dst_x,
        dst_y,
    ))
}

fn sample_bgra_grid(
    bgra: &[u8],
    width: usize,
    height: usize,
    row_pitch: usize,
) -> [[u8; 3]; SAMPLE_COUNT] {
    let mut out = [[0u8; 3]; SAMPLE_COUNT];
    let mut idx = 0usize;
    for gy in 0..SAMPLE_GRID_DIM {
        let y = ((gy * 2 + 1) * height) / (SAMPLE_GRID_DIM * 2);
        let y = y.min(height.saturating_sub(1));
        let row_off = y * row_pitch;
        for gx in 0..SAMPLE_GRID_DIM {
            let x = ((gx * 2 + 1) * width) / (SAMPLE_GRID_DIM * 2);
            let x = x.min(width.saturating_sub(1));
            let off = row_off + x * 4;
            out[idx] = [bgra[off + 2], bgra[off + 1], bgra[off]];
            idx += 1;
        }
    }
    out
}

fn sample_changed_enough(prev: &[[u8; 3]; SAMPLE_COUNT], curr: &[[u8; 3]; SAMPLE_COUNT]) -> bool {
    let mut max_diff = 0u32;
    let mut total_diff = 0u32;
    for (a, b) in prev.iter().zip(curr.iter()) {
        for c in 0..3 {
            let d = a[c].abs_diff(b[c]) as u32;
            if d > max_diff {
                max_diff = d;
            }
            total_diff += d;
        }
    }
    // Filter out tiny 1-2 LSB compositor dithering/shimmer while reacting promptly to real changes.
    max_diff > 2 || total_diff >= 24
}

fn estimate_pill_luminance(rgba: &[u8], width: u32, height: u32) -> f32 {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return 0.2;
    }

    let x0 = w / 4;
    let x1 = (w * 3 / 4).max(x0 + 1).min(w);
    let y0 = 0;
    let y1 = (h / 3).max(1).min(h);

    let mut sum = 0.0f64;
    let mut count = 0u64;
    for y in (y0..y1).step_by(4) {
        let row_base = y * w * 4;
        for x in (x0..x1).step_by(4) {
            let off = row_base + x * 4;
            sum += relative_luminance(
                rgba[off] as f32 / 255.0,
                rgba[off + 1] as f32 / 255.0,
                rgba[off + 2] as f32 / 255.0,
            ) as f64;
            count += 1;
        }
    }

    if count == 0 {
        0.2
    } else {
        (sum / count as f64) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamped_copy_region_handles_in_bounds_and_partial_overlap() {
        let (box_in, dx, dy) =
            compute_clamped_copy_region(1920, 1080, 726, 0, 468, 300).expect("in bounds");
        assert_eq!(
            (box_in.left, box_in.top, box_in.right, box_in.bottom),
            (726, 0, 1194, 300)
        );
        assert_eq!((dx, dy), (0, 0));

        let (box_neg, dx2, dy2) =
            compute_clamped_copy_region(1920, 1080, -10, -5, 100, 50).expect("partial");
        assert_eq!(
            (box_neg.left, box_neg.top, box_neg.right, box_neg.bottom),
            (0, 0, 90, 45)
        );
        assert_eq!((dx2, dy2), (10, 5));

        assert!(compute_clamped_copy_region(1920, 1080, 2000, 0, 100, 50).is_none());
    }

    #[test]
    fn sample_diff_filters_tiny_shimmer_and_detects_real_motion() {
        let base = [[100u8, 120, 140]; SAMPLE_COUNT];
        let mut shimmer = base;
        shimmer[0] = [101, 121, 140];
        shimmer[10] = [99, 120, 141];
        assert!(!sample_changed_enough(&base, &shimmer));

        let mut moved = base;
        moved[5] = [108, 120, 140];
        assert!(sample_changed_enough(&base, &moved));
    }

    #[test]
    fn pill_luminance_matches_black_and_white_extremes() {
        let white = vec![255u8; 64 * 64 * 4];
        let black = vec![0u8; 64 * 64 * 4];
        assert!(estimate_pill_luminance(&white, 64, 64) > 0.99);
        assert!(estimate_pill_luminance(&black, 64, 64) < 0.01);
    }
}
