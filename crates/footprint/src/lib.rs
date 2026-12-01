//! Footprint-budget harness (D1.5, E3 "animation budgets").
//!
//! Budgets are `Unset` until a pilot measurement sets them; an unset budget
//! yields `NoBudget`, never a pass. Summaries and verdicts are pure functions
//! over samples. Sampling backends:
//! * Linux: `/proc/<pid>/{schedstat,status,io}` — used for development and CI.
//! * Windows: not written yet (U-FP-1); the product runs on Windows, so real
//!   budgets can only be checked once that backend exists and is lab-run.

mod sample;

pub use sample::{sample_process, SampleError};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One reading of cumulative process counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    /// Monotonic wall clock, ms.
    pub at_ms: u64,
    /// Cumulative on-CPU time, ns.
    pub cpu_time_ns: u64,
    pub rss_bytes: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    /// Cumulative context switches (voluntary + involuntary): wakeup proxy.
    pub context_switches: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub wall_ms: u64,
    /// Average CPU over the window, percent of one logical core.
    pub cpu_percent_of_core: f64,
    pub peak_rss_bytes: u64,
    pub io_bytes_per_min: f64,
    pub wakeups_per_min: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UsageError {
    #[error("need at least two samples")]
    TooFewSamples,
    #[error("samples are not in time order or counters went backwards at index {0}")]
    NonMonotonic(usize),
    #[error("window is shorter than 1 ms")]
    EmptyWindow,
}

/// Pure summary over a window of samples.
pub fn summarize(samples: &[Sample]) -> Result<Usage, UsageError> {
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return Err(UsageError::TooFewSamples);
    };
    if samples.len() < 2 {
        return Err(UsageError::TooFewSamples);
    }
    for (i, w) in samples.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        if b.at_ms < a.at_ms
            || b.cpu_time_ns < a.cpu_time_ns
            || b.io_read_bytes < a.io_read_bytes
            || b.io_write_bytes < a.io_write_bytes
            || b.context_switches < a.context_switches
        {
            return Err(UsageError::NonMonotonic(i + 1));
        }
    }
    let wall_ms = last.at_ms - first.at_ms;
    if wall_ms == 0 {
        return Err(UsageError::EmptyWindow);
    }
    let minutes = wall_ms as f64 / 60_000.0;
    let io =
        (last.io_read_bytes - first.io_read_bytes) + (last.io_write_bytes - first.io_write_bytes);
    Ok(Usage {
        wall_ms,
        cpu_percent_of_core: (last.cpu_time_ns - first.cpu_time_ns) as f64 / 1e6 / wall_ms as f64
            * 100.0,
        peak_rss_bytes: samples.iter().map(|s| s.rss_bytes).max().unwrap_or(0),
        io_bytes_per_min: io as f64 / minutes,
        wakeups_per_min: (last.context_switches - first.context_switches) as f64 / minutes,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", content = "max", rename_all = "snake_case")]
pub enum Limit {
    Unset,
    Max(f64),
}

/// A budget for one process in one state (e.g. "service idle", "UI focused").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub name: String,
    /// Where the numbers came from (pilot receipt id), or why they are unset.
    pub provenance: String,
    pub cpu_percent_of_core: Limit,
    pub peak_rss_bytes: Limit,
    pub io_bytes_per_min: Limit,
    pub wakeups_per_min: Limit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Within,
    Over,
    /// No budget set yet: not a pass.
    NoBudget,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricVerdict {
    pub metric: &'static str,
    pub measured: f64,
    pub limit: Limit,
    pub verdict: Verdict,
}

pub fn evaluate(usage: &Usage, budget: &Budget) -> Vec<MetricVerdict> {
    let check = |metric, measured: f64, limit: Limit| MetricVerdict {
        metric,
        measured,
        limit,
        verdict: match limit {
            Limit::Unset => Verdict::NoBudget,
            Limit::Max(m) if measured <= m => Verdict::Within,
            Limit::Max(_) => Verdict::Over,
        },
    };
    vec![
        check(
            "cpu_percent_of_core",
            usage.cpu_percent_of_core,
            budget.cpu_percent_of_core,
        ),
        check(
            "peak_rss_bytes",
            usage.peak_rss_bytes as f64,
            budget.peak_rss_bytes,
        ),
        check(
            "io_bytes_per_min",
            usage.io_bytes_per_min,
            budget.io_bytes_per_min,
        ),
        check(
            "wakeups_per_min",
            usage.wakeups_per_min,
            budget.wakeups_per_min,
        ),
    ]
}

/// The whole report passes only if every metric has a budget and is within it.
pub fn passes(verdicts: &[MetricVerdict]) -> bool {
    !verdicts.is_empty() && verdicts.iter().all(|v| v.verdict == Verdict::Within)
}
