//! On-demand Windows 11 system telemetry (CPU, RAM, C:\ Disk, Network, Uptime, and Sparklines).
//!
//! Zero background threads and zero polling: metrics are queried only when
//! [`SystemMonitor::sample`] is invoked while the System tab is open.

use std::mem::size_of;
use std::ptr::{self, addr_of};
use std::time::Instant;

use notchly_core::state::{BatterySnapshot, SPARKLINE_LEN, SystemSnapshot};
use windows::Win32::Foundation::{FILETIME, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::w;

const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const BYTES_PER_KIB: f64 = 1024.0;
/// Bit 1 (`FilterInterface`) of `MIB_IF_ROW2.InterfaceAndOperStatusFlags`.
const FILTER_INTERFACE_MASK: u8 = 0x02;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NetTotals {
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Clone, Copy, Debug)]
struct NetSample {
    totals: NetTotals,
    at: Instant,
}

/// On-demand system telemetry sampler with zero background overhead.
pub struct SystemMonitor {
    prev_cpu: Option<CpuTimes>,
    prev_net: Option<NetSample>,
    cpu_history: [u8; SPARKLINE_LEN],
    ram_history: [u8; SPARKLINE_LEN],
    net_history: [u8; SPARKLINE_LEN],
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemMonitor {
    /// Creates a new `SystemMonitor` and captures an initial CPU baseline so the
    /// first [`sample`](Self::sample) call can compute a real CPU percentage delta.
    /// Network baseline is initialized on the first [`sample`](Self::sample) call.
    pub fn new() -> Self {
        Self {
            prev_cpu: read_cpu_times(),
            prev_net: None,
            cpu_history: [0; SPARKLINE_LEN],
            ram_history: [0; SPARKLINE_LEN],
            net_history: [0; SPARKLINE_LEN],
        }
    }

    /// Samples CPU %, RAM, `C:\` disk space, active network throughput, and system uptime
    /// on demand, pushing each reading into rolling 24-sample sparklines and combining
    /// them with the provided [`BatterySnapshot`].
    pub fn sample(&mut self, battery: BatterySnapshot) -> SystemSnapshot {
        let cpu_percent = match (self.prev_cpu, read_cpu_times()) {
            (Some(prev), Some(curr)) => {
                self.prev_cpu = Some(curr);
                compute_cpu_percent(prev, curr)
            }
            (None, Some(curr)) => {
                self.prev_cpu = Some(curr);
                0.0
            }
            (_, None) => 0.0,
        };

        let (ram_percent, ram_used_gb, ram_total_gb) = read_memory_stats();
        let (disk_percent, disk_free_gb) = read_system_disk_stats();
        let (net_rx_kbps, net_tx_kbps) = self.sample_network_kbps();
        let uptime_secs = unsafe { GetTickCount64() } / 1000;

        push_history(
            &mut self.cpu_history,
            cpu_percent.round().clamp(0.0, 100.0) as u8,
        );
        push_history(
            &mut self.ram_history,
            ram_percent.round().clamp(0.0, 100.0) as u8,
        );
        push_history(
            &mut self.net_history,
            normalize_net_kbps(net_rx_kbps + net_tx_kbps),
        );

        SystemSnapshot {
            cpu_percent,
            ram_percent,
            ram_used_gb,
            ram_total_gb,
            disk_percent,
            disk_free_gb,
            net_rx_kbps,
            net_tx_kbps,
            uptime_secs,
            battery,
            cpu_history: self.cpu_history,
            ram_history: self.ram_history,
            net_history: self.net_history,
        }
    }

    fn sample_network_kbps(&mut self) -> (f32, f32) {
        let now = Instant::now();
        let Some(curr_totals) = read_network_totals() else {
            return (0.0, 0.0);
        };

        let result = match self.prev_net {
            Some(prev) => {
                let dt_secs = now.saturating_duration_since(prev.at).as_secs_f64();
                compute_net_kbps(prev.totals, curr_totals, dt_secs)
            }
            None => (0.0, 0.0),
        };

        self.prev_net = Some(NetSample {
            totals: curr_totals,
            at: now,
        });
        result
    }

    /// Formats an uptime duration in seconds into a compact human-readable string
    /// such as `"45s"`, `"18m"`, `"3h 42m"`, or `"2d 5h"`.
    pub fn format_uptime(secs: u64) -> String {
        let days = secs / 86_400;
        let hours = (secs % 86_400) / 3_600;
        let mins = (secs % 3_600) / 60;

        if days > 0 {
            format!("{days}d {hours}h")
        } else if hours > 0 {
            format!("{hours}h {mins}m")
        } else if mins > 0 {
            format!("{mins}m")
        } else {
            format!("{secs}s")
        }
    }
}

/// Shifts a rolling sparkline history left by one slot and appends the newest `0..=100` sample.
fn push_history(history: &mut [u8; SPARKLINE_LEN], sample: u8) {
    history.copy_within(1.., 0);
    history[SPARKLINE_LEN - 1] = sample.min(100);
}

/// Log-scales combined network throughput (`KB/s`) into `0..=100` so both light background
/// traffic (~10 KB/s) and heavy downloads (~30 MB/s+) render a lively, readable sparkline.
fn normalize_net_kbps(total_kbps: f32) -> u8 {
    if !total_kbps.is_finite() || total_kbps <= 0.05 {
        return 0;
    }
    let scaled = ((1.0 + f64::from(total_kbps)).log10() / 4.5) * 100.0;
    scaled.round().clamp(1.0, 100.0) as u8
}

/// Computes `(rx_kbps, tx_kbps)` in KB/s from two cumulative byte totals and elapsed seconds.
fn compute_net_kbps(prev: NetTotals, curr: NetTotals, delta_secs: f64) -> (f32, f32) {
    if !delta_secs.is_finite() || delta_secs <= 1e-6 {
        return (0.0, 0.0);
    }
    let rx_delta = curr.rx_bytes.saturating_sub(prev.rx_bytes) as f64;
    let tx_delta = curr.tx_bytes.saturating_sub(prev.tx_bytes) as f64;
    let rx_kbps = (rx_delta / BYTES_PER_KIB / delta_secs).max(0.0) as f32;
    let tx_kbps = (tx_delta / BYTES_PER_KIB / delta_secs).max(0.0) as f32;
    (rx_kbps, tx_kbps)
}

fn read_network_totals() -> Option<NetTotals> {
    let mut table_ptr: *mut MIB_IF_TABLE2 = ptr::null_mut();
    let status = unsafe { GetIfTable2(&mut table_ptr) };
    if status != NO_ERROR || table_ptr.is_null() {
        return None;
    }

    let totals = unsafe {
        let count = (*table_ptr).NumEntries as usize;
        let first_row = addr_of!((*table_ptr).Table).cast::<MIB_IF_ROW2>();
        let rows = std::slice::from_raw_parts(first_row, count);

        let mut rx_bytes = 0u64;
        let mut tx_bytes = 0u64;
        for row in rows {
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            if (row.InterfaceAndOperStatusFlags._bitfield & FILTER_INTERFACE_MASK) != 0 {
                continue;
            }
            rx_bytes = rx_bytes.saturating_add(row.InOctets);
            tx_bytes = tx_bytes.saturating_add(row.OutOctets);
        }

        FreeMibTable(table_ptr.cast());
        NetTotals { rx_bytes, tx_bytes }
    };

    Some(totals)
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((u64::from(ft.dwHighDateTime)) << 32) | u64::from(ft.dwLowDateTime)
}

fn read_cpu_times() -> Option<CpuTimes> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok();
    if !ok {
        return None;
    }
    Some(CpuTimes {
        idle: filetime_to_u64(idle),
        kernel: filetime_to_u64(kernel),
        user: filetime_to_u64(user),
    })
}

/// Computes CPU utilization (`0.0..=100.0`) from two `GetSystemTimes` readings.
/// Note: Win32 `kernel` time includes `idle` time.
fn compute_cpu_percent(prev: CpuTimes, curr: CpuTimes) -> f32 {
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    let kernel_delta = curr.kernel.saturating_sub(prev.kernel);
    let user_delta = curr.user.saturating_sub(prev.user);

    let total_delta = kernel_delta.saturating_add(user_delta);
    if total_delta == 0 {
        return 0.0;
    }

    let busy_delta = total_delta.saturating_sub(idle_delta);
    let pct = (busy_delta as f64 / total_delta as f64) * 100.0;
    pct.clamp(0.0, 100.0) as f32
}

fn read_memory_stats() -> (f32, f32, f32) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_err() || mem.ullTotalPhys == 0 {
        return (0.0, 0.0, 0.0);
    }

    let total = mem.ullTotalPhys;
    let used = total.saturating_sub(mem.ullAvailPhys);
    let total_gb = (total as f64 / BYTES_PER_GIB) as f32;
    let used_gb = (used as f64 / BYTES_PER_GIB) as f32;
    let percent = ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
    (percent, used_gb, total_gb)
}

fn read_system_disk_stats() -> (f32, f32) {
    let mut free_avail = 0u64;
    let mut total_bytes = 0u64;
    let mut total_free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            w!("C:\\"),
            Some(&mut free_avail),
            Some(&mut total_bytes),
            Some(&mut total_free),
        )
    }
    .is_ok();
    if !ok || total_bytes == 0 {
        return (0.0, 0.0);
    }

    let used_bytes = total_bytes.saturating_sub(free_avail);
    let percent = ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32;
    let free_gb = (free_avail as f64 / BYTES_PER_GIB) as f32;
    (percent, free_gb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_uptime_ranges() {
        assert_eq!(SystemMonitor::format_uptime(0), "0s");
        assert_eq!(SystemMonitor::format_uptime(45), "45s");
        assert_eq!(SystemMonitor::format_uptime(60), "1m");
        assert_eq!(
            SystemMonitor::format_uptime(3 * 3600 + 42 * 60 + 19),
            "3h 42m"
        );
        assert_eq!(
            SystemMonitor::format_uptime(2 * 86_400 + 5 * 3600 + 11 * 60),
            "2d 5h"
        );
    }

    #[test]
    fn cpu_delta_calculation_and_clamping() {
        // 50% busy: kernel(+100 includes idle+50), user(+0) -> busy 50 / total 100 = 50%.
        let prev = CpuTimes {
            idle: 1000,
            kernel: 2000,
            user: 500,
        };
        let curr = CpuTimes {
            idle: 1050,
            kernel: 2100,
            user: 500,
        };
        let pct = compute_cpu_percent(prev, curr);
        assert!((pct - 50.0).abs() < 0.01);

        // Zero delta -> 0.0%
        assert_eq!(compute_cpu_percent(prev, prev), 0.0);

        // 100% busy (idle unchanged)
        let full = CpuTimes {
            idle: 1000,
            kernel: 2100,
            user: 600,
        };
        assert_eq!(compute_cpu_percent(prev, full), 100.0);

        // Anomalous idle > total clamps cleanly to 0.0%
        let anomalous = CpuTimes {
            idle: 5000,
            kernel: 2010,
            user: 500,
        };
        assert_eq!(compute_cpu_percent(prev, anomalous), 0.0);
    }

    #[test]
    fn sparkline_history_shifts_and_clamps() {
        let mut hist = [0u8; SPARKLINE_LEN];
        for i in 1..=SPARKLINE_LEN {
            push_history(&mut hist, i as u8);
        }
        assert_eq!(hist[0], 1);
        assert_eq!(hist[SPARKLINE_LEN - 1], SPARKLINE_LEN as u8);

        // Next push drops oldest (1) and clamps values above 100.
        push_history(&mut hist, 150);
        assert_eq!(hist[0], 2);
        assert_eq!(hist[SPARKLINE_LEN - 2], SPARKLINE_LEN as u8);
        assert_eq!(hist[SPARKLINE_LEN - 1], 100);
    }

    #[test]
    fn network_delta_and_sparkline_normalization() {
        let prev = NetTotals {
            rx_bytes: 10_000,
            tx_bytes: 5_000,
        };
        let curr = NetTotals {
            rx_bytes: 10_000 + 200 * 1024, // +200 KB in 2s -> 100 KB/s
            tx_bytes: 5_000 + 50 * 1024,   // +50 KB in 2s -> 25 KB/s
        };
        let (rx, tx) = compute_net_kbps(prev, curr, 2.0);
        assert!((rx - 100.0).abs() < 0.01);
        assert!((tx - 25.0).abs() < 0.01);

        // Zero or negative dt yields 0.0 cleanly.
        assert_eq!(compute_net_kbps(prev, curr, 0.0), (0.0, 0.0));
        assert_eq!(compute_net_kbps(prev, curr, -1.0), (0.0, 0.0));

        // Counter reset (curr < prev) saturates cleanly at 0.0.
        assert_eq!(compute_net_kbps(curr, prev, 1.0), (0.0, 0.0));

        // Log-scaled sparkline values are monotonic and bounded.
        let idle = normalize_net_kbps(0.0);
        let light = normalize_net_kbps(10.0);
        let medium = normalize_net_kbps(500.0);
        let heavy = normalize_net_kbps(50_000.0);
        assert_eq!(idle, 0);
        assert!(light > idle && light < medium);
        assert!(medium < heavy && heavy <= 100);
    }

    #[test]
    fn samples_live_windows_telemetry_in_valid_bounds() {
        let mut monitor = SystemMonitor::new();
        let snap = monitor.sample(BatterySnapshot::default());
        assert!((0.0..=100.0).contains(&snap.cpu_percent));
        assert!((0.0..=100.0).contains(&snap.ram_percent));
        assert!(snap.ram_total_gb > 0.0);
        assert!((0.0..=100.0).contains(&snap.disk_percent));
        // Very first sample initializes network baseline and reports 0.0 KB/s.
        assert_eq!(snap.net_rx_kbps, 0.0);
        assert_eq!(snap.net_tx_kbps, 0.0);
        assert_eq!(
            snap.ram_history[SPARKLINE_LEN - 1],
            snap.ram_percent.round().clamp(0.0, 100.0) as u8
        );
    }
}
