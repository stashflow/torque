use serde::{Deserialize, Serialize};
use thiserror::Error;
use torque_profiles::{BuildContext, Lookup, ProfilePack};

/// All thresholds, unitless ratios unless noted. Meanings in docs/RADAR.md.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RadarThresholds {
    /// Median(GPU busy / frame time) at or above which the window is GPU-bound.
    pub gpu_bound_busy_ratio: f64,
    /// Median(CPU busy / frame time) at or above which (and not GPU-bound) it is CPU-bound.
    pub cpu_bound_busy_ratio: f64,
    /// Both medians at or below this, with steady pacing: frame-limited (cap / sync).
    pub limited_max_busy_ratio: f64,
    /// Coefficient of variation of frame time at or above which pacing is poor.
    pub pacing_cv: f64,
    /// P99 / P50 frame time at or above which pacing is poor.
    pub pacing_p99_over_p50: f64,
    /// Target-process VRAM usage / budget at or above which it is VRAM-bound.
    pub vram_usage_over_budget: f64,
    /// Minimum frames per window.
    pub min_frames: f64,
    /// Minimum fraction of frames with both CPU and GPU busy known.
    pub min_known_fraction: f64,
}

pub const THRESHOLD_KEYS: [&str; 8] = [
    "radar.gpu_bound_busy_ratio",
    "radar.cpu_bound_busy_ratio",
    "radar.limited_max_busy_ratio",
    "radar.pacing_cv",
    "radar.pacing_p99_over_p50",
    "radar.vram_usage_over_budget",
    "radar.min_frames",
    "radar.min_known_fraction",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdStatus {
    /// Every value is `verified` (lab-calibrated) in the pack.
    Verified,
    /// At least one value is `unverified`; results must say so.
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ThresholdError {
    #[error("threshold {key} is unset in the profile pack: {missing}")]
    Unset { key: &'static str, missing: String },
    #[error("threshold {0} has no applicable entry")]
    Missing(&'static str),
    #[error("threshold {key} has an invalid value: {detail}")]
    Invalid { key: &'static str, detail: String },
}

impl RadarThresholds {
    pub fn validate(&self) -> Result<(), ThresholdError> {
        let ratio = |key: &'static str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && v >= lo && v <= hi {
                Ok(())
            } else {
                Err(ThresholdError::Invalid {
                    key,
                    detail: format!("{v} outside [{lo}, {hi}]"),
                })
            }
        };
        ratio(THRESHOLD_KEYS[0], self.gpu_bound_busy_ratio, 0.0, 1.0)?;
        ratio(THRESHOLD_KEYS[1], self.cpu_bound_busy_ratio, 0.0, 1.0)?;
        ratio(THRESHOLD_KEYS[2], self.limited_max_busy_ratio, 0.0, 1.0)?;
        ratio(THRESHOLD_KEYS[3], self.pacing_cv, 0.0, 10.0)?;
        ratio(THRESHOLD_KEYS[4], self.pacing_p99_over_p50, 1.0, 100.0)?;
        ratio(THRESHOLD_KEYS[5], self.vram_usage_over_budget, 0.0, 10.0)?;
        ratio(THRESHOLD_KEYS[6], self.min_frames, 2.0, 1e7)?;
        ratio(THRESHOLD_KEYS[7], self.min_known_fraction, 0.0, 1.0)?;
        if self.limited_max_busy_ratio >= self.gpu_bound_busy_ratio.min(self.cpu_bound_busy_ratio) {
            return Err(ThresholdError::Invalid {
                key: THRESHOLD_KEYS[2],
                detail: "must be below both bound ratios".into(),
            });
        }
        Ok(())
    }

    /// Reads every `radar.*` key from `pack` for `ctx`.
    pub fn from_pack(
        pack: &ProfilePack,
        ctx: &BuildContext,
    ) -> Result<(Self, ThresholdStatus), ThresholdError> {
        let mut vals = [0.0f64; 8];
        let mut all_verified = true;
        for (i, key) in THRESHOLD_KEYS.iter().enumerate() {
            let v = match pack.lookup(key, ctx) {
                Lookup::Verified(v, _) => v,
                Lookup::Unverified(v, _) => {
                    all_verified = false;
                    v
                }
                Lookup::Unset { missing } => {
                    return Err(ThresholdError::Unset {
                        key,
                        missing: missing.to_owned(),
                    })
                }
                Lookup::NotApplicable => return Err(ThresholdError::Missing(key)),
            };
            vals[i] = v.as_f64().ok_or_else(|| ThresholdError::Invalid {
                key,
                detail: format!("{v} is not a number"),
            })?;
        }
        let t = Self {
            gpu_bound_busy_ratio: vals[0],
            cpu_bound_busy_ratio: vals[1],
            limited_max_busy_ratio: vals[2],
            pacing_cv: vals[3],
            pacing_p99_over_p50: vals[4],
            vram_usage_over_budget: vals[5],
            min_frames: vals[6],
            min_known_fraction: vals[7],
        };
        t.validate()?;
        Ok((
            t,
            if all_verified {
                ThresholdStatus::Verified
            } else {
                ThresholdStatus::Unverified
            },
        ))
    }
}
