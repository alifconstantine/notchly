//! Laptop battery and power status service powered by `GetSystemPowerStatus`.

use notchly_core::state::BatterySnapshot;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

const AC_LINE_ONLINE: u8 = 1;
const BATTERY_FLAG_CHARGING: u8 = 8;
const BATTERY_FLAG_NO_BATTERY: u8 = 128;
const BATTERY_FLAG_UNKNOWN: u8 = 255;
const LOW_BATTERY_THRESHOLD: u8 = 20;
const LOW_BATTERY_RESET_HYSTERESIS: u8 = 22;

/// Queries Windows power/battery status and detects meaningful transitions
/// (plugged in, unplugged, charging changes, and low-battery threshold crossings).
pub struct PowerService {
    last_event_state: BatterySnapshot,
    low_notified: bool,
}

impl Default for PowerService {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerService {
    /// Creates a new `PowerService` seeded with the current power state so startup
    /// does not emit a spurious transition toast.
    pub fn new() -> Self {
        let initial = query_battery_snapshot();
        let low_notified = initial.present
            && !initial.ac_online
            && !initial.charging
            && initial.percent <= LOW_BATTERY_THRESHOLD;
        Self {
            last_event_state: initial,
            low_notified,
        }
    }

    /// Reads a fresh [`BatterySnapshot`] on demand without consuming pending transition events.
    pub fn sample(&mut self) -> BatterySnapshot {
        query_battery_snapshot()
    }

    /// Returns `Some(BatterySnapshot)` only when charging/AC state changed or
    /// battery crossed the low-battery threshold (`<= 20%`).
    pub fn poll_event(&mut self) -> Option<BatterySnapshot> {
        let current = query_battery_snapshot();
        let prev = self.last_event_state;
        self.last_event_state = current;

        if detect_power_transition(prev, current, &mut self.low_notified) {
            Some(current)
        } else {
            None
        }
    }
}

fn query_battery_snapshot() -> BatterySnapshot {
    let mut status = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    if !ok {
        return BatterySnapshot::default();
    }
    parse_power_status(&status)
}

fn parse_power_status(status: &SYSTEM_POWER_STATUS) -> BatterySnapshot {
    let flag_unknown = status.BatteryFlag == BATTERY_FLAG_UNKNOWN;
    let no_battery = !flag_unknown && (status.BatteryFlag & BATTERY_FLAG_NO_BATTERY) != 0;
    let percent_valid = status.BatteryLifePercent <= 100;
    let present = !no_battery && (!flag_unknown || percent_valid);

    let ac_online = status.ACLineStatus == AC_LINE_ONLINE;
    let charging = present && !flag_unknown && (status.BatteryFlag & BATTERY_FLAG_CHARGING) != 0;
    let percent = if present && percent_valid {
        status.BatteryLifePercent
    } else {
        0
    };
    let energy_saver = status.SystemStatusFlag == 1;
    let remaining_secs = if present && !ac_online && status.BatteryLifeTime != u32::MAX {
        Some(status.BatteryLifeTime)
    } else {
        None
    };

    BatterySnapshot {
        present,
        percent,
        charging,
        ac_online,
        energy_saver,
        remaining_secs,
    }
}

fn detect_power_transition(
    prev: BatterySnapshot,
    curr: BatterySnapshot,
    low_notified: &mut bool,
) -> bool {
    if !curr.present {
        *low_notified = false;
        return false;
    }

    // Reset low-battery latch once plugged in, charging, or recovered above hysteresis.
    if curr.ac_online || curr.charging || curr.percent >= LOW_BATTERY_RESET_HYSTERESIS {
        *low_notified = false;
    }

    if prev.present && (prev.ac_online != curr.ac_online || prev.charging != curr.charging) {
        return true;
    }

    if !curr.ac_online && !curr.charging && curr.percent <= LOW_BATTERY_THRESHOLD && !*low_notified
    {
        *low_notified = true;
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_charging_laptop_status() {
        let raw = SYSTEM_POWER_STATUS {
            ACLineStatus: 1,
            BatteryFlag: BATTERY_FLAG_CHARGING | 1,
            BatteryLifePercent: 78,
            SystemStatusFlag: 0,
            BatteryLifeTime: u32::MAX,
            BatteryFullLifeTime: u32::MAX,
        };
        let snap = parse_power_status(&raw);
        assert!(snap.present);
        assert_eq!(snap.percent, 78);
        assert!(snap.charging);
        assert!(snap.ac_online);
        assert!(!snap.energy_saver);
        assert_eq!(snap.remaining_secs, None);
    }

    #[test]
    fn parses_desktop_without_battery() {
        let raw = SYSTEM_POWER_STATUS {
            ACLineStatus: 1,
            BatteryFlag: BATTERY_FLAG_NO_BATTERY,
            BatteryLifePercent: 255,
            SystemStatusFlag: 0,
            BatteryLifeTime: u32::MAX,
            BatteryFullLifeTime: u32::MAX,
        };
        let snap = parse_power_status(&raw);
        assert!(!snap.present);
        assert_eq!(snap.percent, 0);
        assert!(!snap.charging);
        assert!(snap.ac_online);
        assert_eq!(snap.remaining_secs, None);
    }

    #[test]
    fn detects_plug_unplug_and_low_battery_once() {
        let discharging = BatterySnapshot {
            present: true,
            percent: 25,
            charging: false,
            ac_online: false,
            energy_saver: false,
            remaining_secs: Some(3600),
        };
        let mut low_notified = false;

        // Steady discharge above threshold -> no event.
        assert!(!detect_power_transition(
            discharging,
            discharging,
            &mut low_notified
        ));

        // Plugged in -> event.
        let plugged = BatterySnapshot {
            charging: true,
            ac_online: true,
            remaining_secs: None,
            ..discharging
        };
        assert!(detect_power_transition(
            discharging,
            plugged,
            &mut low_notified
        ));

        // Unplugged -> event.
        assert!(detect_power_transition(
            plugged,
            discharging,
            &mut low_notified
        ));

        // Crosses <= 20% -> event fires once.
        let low = BatterySnapshot {
            percent: 20,
            ..discharging
        };
        assert!(detect_power_transition(discharging, low, &mut low_notified));
        assert!(low_notified);

        // Continues draining to 19% -> does not spam.
        let lower = BatterySnapshot { percent: 19, ..low };
        assert!(!detect_power_transition(low, lower, &mut low_notified));
    }
}
