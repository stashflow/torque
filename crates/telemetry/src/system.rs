//! System counters (CPU, memory, power) behind a trait, so Radar and the
//! simulator share one shape. Semantics verified against Microsoft Learn
//! (GetSystemTimes, MEMORYSTATUSEX, SYSTEM_POWER_STATUS), see
//! docs/TELEMETRY.md.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SystemSample {
    pub at_ms: u64,
    /// Whole-system CPU busy over the interval since the previous sample,
    /// percent of all logical processors. `None` for the first sample.
    pub cpu_busy_percent: Option<f64>,
    pub memory_available_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    /// `None` when Windows reports "Unknown status" (255).
    pub on_ac_power: Option<bool>,
}

/// Raw GetSystemTimes values, in 100 ns ticks summed across processors.
/// Kernel time *includes* idle time (documented).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

/// Busy percent between two readings: (Δkernel + Δuser − Δidle) / (Δkernel + Δuser).
/// `None` if counters went backwards or no time elapsed.
pub fn cpu_busy_percent(prev: CpuTimes, cur: CpuTimes) -> Option<f64> {
    let idle = cur.idle.checked_sub(prev.idle)?;
    let total = cur
        .kernel
        .checked_sub(prev.kernel)?
        .checked_add(cur.user.checked_sub(prev.user)?)?;
    if total == 0 || idle > total {
        return None;
    }
    Some((total - idle) as f64 / total as f64 * 100.0)
}

/// Maps SYSTEM_POWER_STATUS.ACLineStatus: 0 offline, 1 online, 255 unknown.
pub fn ac_line_status(raw: u8) -> Option<bool> {
    match raw {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub trait SystemCounters {
    fn sample(&mut self, at_ms: u64) -> SystemSample;
}
