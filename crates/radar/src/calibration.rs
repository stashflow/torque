//! Calibration harness (A8: "thresholds in profile packs, calibrated on the
//! bench rig"). Pure functions over labeled windows:
//! * `evaluate` — confusion matrix and accuracy for fixed thresholds;
//! * `sweep` — grid search on a training set (deterministic tie-break);
//! * `held_out` — calibrate on train, report on a disjoint test set;
//! * `to_pack_entries` — candidate `radar.*` entries, always `unverified`
//!   (only an owner lab run can produce `verified` values);
//! * `intervention_agrees` — the "agreement with intervention response" check.

use crate::classify::{classify, Bottleneck, RadarInput};
use crate::thresholds::{RadarThresholds, ThresholdStatus, THRESHOLD_KEYS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use torque_telemetry::recording::VramReading;
use torque_telemetry::FrameRecord;

#[derive(Debug, Clone, PartialEq)]
pub struct LabeledWindow {
    pub truth: Bottleneck,
    pub frames: Vec<FrameRecord>,
    pub vram: Option<VramReading>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConfusionMatrix {
    /// (truth, predicted) -> count
    pub counts: BTreeMap<String, BTreeMap<String, usize>>,
    pub total: usize,
    pub correct: usize,
    pub undetermined: usize,
}

impl ConfusionMatrix {
    pub fn accuracy(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.correct as f64 / self.total as f64
        }
    }

    pub fn recall(&self, class: Bottleneck) -> Option<f64> {
        let row = self.counts.get(&name(class))?;
        let n: usize = row.values().sum();
        (n > 0).then(|| row.get(&name(class)).copied().unwrap_or(0) as f64 / n as f64)
    }
}

fn name(b: Bottleneck) -> String {
    serde_json::to_value(b)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

pub fn evaluate(windows: &[LabeledWindow], t: &RadarThresholds) -> ConfusionMatrix {
    let mut m = ConfusionMatrix::default();
    for w in windows {
        let r = classify(
            &RadarInput {
                frames: &w.frames,
                vram: w.vram,
            },
            t,
            ThresholdStatus::Unverified,
        );
        *m.counts
            .entry(name(w.truth))
            .or_default()
            .entry(name(r.label))
            .or_default() += 1;
        m.total += 1;
        if r.label == w.truth {
            m.correct += 1;
        }
        if r.label == Bottleneck::Undetermined {
            m.undetermined += 1;
        }
    }
    m
}

/// Candidate values per swept threshold; unlisted thresholds keep `base`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub gpu_bound_busy_ratio: Vec<f64>,
    pub cpu_bound_busy_ratio: Vec<f64>,
    pub limited_max_busy_ratio: Vec<f64>,
    pub pacing_cv: Vec<f64>,
}

/// Exhaustive grid search; invalid combinations are skipped. Ties keep the
/// first combination in grid order, so results are reproducible.
pub fn sweep(
    train: &[LabeledWindow],
    base: &RadarThresholds,
    grid: &Grid,
) -> Option<(RadarThresholds, f64)> {
    let mut best: Option<(RadarThresholds, f64)> = None;
    for &g in &grid.gpu_bound_busy_ratio {
        for &c in &grid.cpu_bound_busy_ratio {
            for &l in &grid.limited_max_busy_ratio {
                for &p in &grid.pacing_cv {
                    let t = RadarThresholds {
                        gpu_bound_busy_ratio: g,
                        cpu_bound_busy_ratio: c,
                        limited_max_busy_ratio: l,
                        pacing_cv: p,
                        ..*base
                    };
                    if t.validate().is_err() {
                        continue;
                    }
                    let acc = evaluate(train, &t).accuracy();
                    if best.as_ref().is_none_or(|(_, b)| acc > *b) {
                        best = Some((t, acc));
                    }
                }
            }
        }
    }
    best
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldOutReport {
    pub thresholds: RadarThresholds,
    pub train_accuracy: f64,
    pub test_accuracy: f64,
    pub test_matrix: ConfusionMatrix,
}

pub fn held_out(
    train: &[LabeledWindow],
    test: &[LabeledWindow],
    base: &RadarThresholds,
    grid: &Grid,
) -> Option<HeldOutReport> {
    let (t, train_accuracy) = sweep(train, base, grid)?;
    let test_matrix = evaluate(test, &t);
    Some(HeldOutReport {
        thresholds: t,
        train_accuracy,
        test_accuracy: test_matrix.accuracy(),
        test_matrix,
    })
}

/// Candidate pack entries. Always `unverified`: a calibration on simulated or
/// synthetic data never yields verified thresholds.
pub fn to_pack_entries(
    t: &RadarThresholds,
    derived_from: &str,
    recorded_by: &str,
    recorded_on: &str,
) -> serde_json::Value {
    let values = [
        t.gpu_bound_busy_ratio,
        t.cpu_bound_busy_ratio,
        t.limited_max_busy_ratio,
        t.pacing_cv,
        t.pacing_p99_over_p50,
        t.vram_usage_over_budget,
        t.min_frames,
        t.min_known_fraction,
    ];
    serde_json::Value::Array(
        THRESHOLD_KEYS
            .iter()
            .zip(values)
            .map(|(k, v)| {
                serde_json::json!({
                    "key": k,
                    "value": {"status": "unverified", "value": v},
                    "provenance": {"source": {"kind": "derived", "from": derived_from}, "recorded_by": recorded_by, "recorded_on": recorded_on},
                    "applies_to": {"title": null, "game_build": null, "driver": null, "os_build": null}
                })
            })
            .collect(),
    )
}

/// Expected response to lowering render resolution (GPU work falls, CPU work
/// does not): GPU/VRAM-bound windows should speed up beyond run-to-run noise;
/// CPU-bound and frame-limited windows should not. Pacing-bound has no
/// single expectation (`None`). This is the hypothesis LAB-RADAR-1 tests.
pub fn intervention_agrees(
    label: Bottleneck,
    fps_change_percent: f64,
    noise_percent: f64,
) -> Option<bool> {
    if !fps_change_percent.is_finite() || !noise_percent.is_finite() || noise_percent < 0.0 {
        return None;
    }
    match label {
        Bottleneck::GpuBound | Bottleneck::VramBound => Some(fps_change_percent > noise_percent),
        Bottleneck::CpuBound | Bottleneck::FrameLimited => {
            Some(fps_change_percent.abs() <= noise_percent)
        }
        Bottleneck::PacingBound | Bottleneck::Undetermined => None,
    }
}
