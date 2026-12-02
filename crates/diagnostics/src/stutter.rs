//! Stutter Map and Cause Finder.
//!
//! A stutter is a rendered frame whose time exceeds both `factor` × the
//! rolling median of the preceding `window` frames and an absolute floor.
//! Cause Finder ranks probable causes for each stutter by temporal overlap
//! with context signals (shader compilation, disk stall, VRAM over budget,
//! DPC/ISR latency, thermal/power throttling, background process start)
//! supplied by probes. With no overlapping signal the cause is "unknown"
//! — never guessed.

use serde::{Deserialize, Serialize};
use torque_stats::percentile;
use torque_telemetry::FrameRecord;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StutterConfig {
    pub window: usize,
    pub factor: f64,
    pub floor_ms: f64,
}

impl Default for StutterConfig {
    /// Starting points, not calibrated (U-P9-1).
    fn default() -> Self {
        Self {
            window: 60,
            factor: 2.0,
            floor_ms: 25.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StutterEvent {
    pub t_ms: f64,
    pub frame_ms: f64,
    pub baseline_ms: f64,
}

pub fn detect(frames: &[FrameRecord], cfg: &StutterConfig) -> Vec<StutterEvent> {
    let tracked = frames.iter().any(|f| f.is_rendered().is_some());
    let r: Vec<&FrameRecord> = frames
        .iter()
        .filter(|f| !tracked || f.is_rendered() == Some(true))
        .collect();
    let mut out = Vec::new();
    for i in cfg.window.max(1)..r.len() {
        let mut w: Vec<f64> = r[i - cfg.window.max(1)..i]
            .iter()
            .map(|f| f.ms_between_presents)
            .collect();
        w.sort_by(f64::total_cmp);
        let Ok(base) = percentile(&w, 50.0) else {
            continue;
        };
        let ft = r[i].ms_between_presents;
        if ft > base * cfg.factor && ft > cfg.floor_ms {
            out.push(StutterEvent {
                t_ms: r[i].cpu_start_ms,
                frame_ms: ft,
                baseline_ms: base,
            });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    ShaderCompile,
    DiskStall,
    VramOverBudget,
    DpcIsrLatency,
    Throttling,
    BackgroundProcess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub kind: SignalKind,
    pub start_ms: f64,
    pub end_ms: f64,
    /// Evidence reference shown to the user (probe id and value).
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedCause {
    pub kind: SignalKind,
    pub score: f64,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attribution {
    pub event: StutterEvent,
    /// Best first; empty = unknown cause.
    pub causes: Vec<RankedCause>,
}

/// Score = 1 for a signal active during the stutter frame, decaying
/// linearly to 0 at `slack_ms` before/after. Ties keep signal-kind order.
pub fn attribute(events: &[StutterEvent], signals: &[Signal], slack_ms: f64) -> Vec<Attribution> {
    events
        .iter()
        .map(|e| {
            let (fs, fe) = (e.t_ms, e.t_ms + e.frame_ms);
            let mut causes: Vec<RankedCause> = signals
                .iter()
                .filter_map(|s| {
                    let gap = if s.end_ms < fs {
                        fs - s.end_ms
                    } else if s.start_ms > fe {
                        s.start_ms - fe
                    } else {
                        0.0
                    };
                    let score = if slack_ms > 0.0 {
                        1.0 - gap / slack_ms
                    } else if gap == 0.0 {
                        1.0
                    } else {
                        0.0
                    };
                    (score > 0.0).then(|| RankedCause {
                        kind: s.kind,
                        score,
                        evidence: s.evidence.clone(),
                    })
                })
                .collect();
            causes.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.kind.cmp(&b.kind)));
            Attribution { event: *e, causes }
        })
        .collect()
}
