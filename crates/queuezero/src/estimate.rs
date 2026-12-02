//! Queue estimation from present timing.
//!
//! PresentMon's `MsGPULatency` is the time from the start of a frame's CPU
//! work until the GPU starts on it (README, PresentMon 2.6.1), so it
//! *includes* the frame's own CPU time (`MsCPUBusy`, start → Present).
//! Queueing is therefore `max(0, MsGPULatency − MsCPUBusy)`: the wait between
//! Present and the GPU starting. Divided by the frame interval it gives the
//! frames queued ahead of the GPU.
//!
//! Latency proxy = MsCPUBusy + MsUntilDisplayed: CPU start → Present → on
//! screen. It omits input sampling, OS input latency and display scan-out/
//! pixel response, so it is a *proxy* for comparisons on one machine, never
//! an input-to-photon number (that needs the LAB-LAT-1 photodiode setup).

use serde::{Deserialize, Serialize};
use torque_stats::percentile;
use torque_telemetry::FrameRecord;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct QueueEstimate {
    pub frames: usize,
    /// Median frames queued ahead of the GPU.
    pub median_queue_frames: f64,
    pub p90_queue_frames: f64,
    pub median_latency_proxy_ms: Option<f64>,
    /// Throughput over the window (rendered FPS).
    pub fps: f64,
}

fn med(mut v: Vec<f64>, p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    percentile(&v, p).ok()
}

/// `None` if no frame carries GPU latency (e.g. `--no_track_gpu`).
pub fn estimate(frames: &[FrameRecord]) -> Option<QueueEstimate> {
    let tracked = frames.iter().any(|f| f.is_rendered().is_some());
    let rendered: Vec<&FrameRecord> = frames
        .iter()
        .filter(|f| !tracked || f.is_rendered() == Some(true))
        .collect();
    let q: Vec<f64> = rendered
        .iter()
        .filter_map(|f| Some((f.gpu_latency_ms? - f.cpu_busy_ms?).max(0.0) / f.ms_between_presents))
        .filter(|x| x.is_finite())
        .collect();
    let lat: Vec<f64> = rendered
        .iter()
        .filter_map(|f| Some(f.cpu_busy_ms? + f.ms_until_displayed?))
        .collect();
    let total: f64 = rendered.iter().map(|f| f.ms_between_presents).sum();
    Some(QueueEstimate {
        frames: rendered.len(),
        median_queue_frames: med(q.clone(), 50.0)?,
        p90_queue_frames: med(q, 90.0)?,
        median_latency_proxy_ms: med(lat, 50.0),
        fps: if total > 0.0 {
            1000.0 * rendered.len() as f64 / total
        } else {
            0.0
        },
    })
}
