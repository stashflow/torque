//! Adaptive frame-cap controller.
//!
//! Idea: when GPU-bound with a deep queue, cap the frame rate slightly below
//! what the GPU sustains, so the CPU stops running ahead and the queue
//! drains; latency falls while throughput stays within tolerance. The
//! controller adjusts a *margin* below measured uncapped throughput:
//! * throughput loss above tolerance → narrow the margin (cap higher);
//! * otherwise, queue above target + dead band → widen it (cap lower);
//! * otherwise hold. The cap is *not* relaxed just because the queue is
//!   short: a short queue is the cap working, and relaxing it refills the
//!   queue (a limit cycle found in simulation). Steps are bounded.
//!
//! All gains/thresholds are configuration (from a pack), not facts; the
//! defaults below are simulator starting points (U-P4-1).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ControllerConfig {
    /// Desired median queue depth, frames.
    pub target_queue_frames: f64,
    /// No change while |queue − target| ≤ this.
    pub dead_band_frames: f64,
    /// Margin step per update, fraction of throughput.
    pub step: f64,
    pub min_margin: f64,
    pub max_margin: f64,
    /// Largest acceptable throughput loss vs uncapped, fraction.
    pub max_throughput_loss: f64,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            target_queue_frames: 0.3,
            dead_band_frames: 0.15,
            step: 0.01,
            min_margin: 0.0,
            max_margin: 0.10,
            max_throughput_loss: 0.03,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ControllerState {
    pub margin: f64,
    /// Uncapped throughput reference, FPS (re-measured by the caller when
    /// the scene changes).
    pub reference_fps: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub median_queue_frames: f64,
    pub fps: f64,
}

/// One controller update. Returns the new state and the cap to apply (FPS).
/// Invalid input leaves the state unchanged and the cap at the reference.
pub fn step(
    cfg: &ControllerConfig,
    s: ControllerState,
    obs: Observation,
) -> (ControllerState, f64) {
    let valid = obs.median_queue_frames.is_finite()
        && obs.fps.is_finite()
        && obs.fps > 0.0
        && s.reference_fps > 0.0;
    if !valid {
        return (s, s.reference_fps * (1.0 - s.margin));
    }
    let loss = 1.0 - obs.fps / s.reference_fps;
    let err = obs.median_queue_frames - cfg.target_queue_frames;
    let mut m = s.margin;
    if loss > cfg.max_throughput_loss {
        m -= cfg.step;
    } else if err > cfg.dead_band_frames {
        m += cfg.step;
    }
    let m = m.clamp(cfg.min_margin, cfg.max_margin);
    let ns = ControllerState { margin: m, ..s };
    (ns, s.reference_fps * (1.0 - m))
}
