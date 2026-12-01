use crate::thresholds::{RadarThresholds, ThresholdStatus};
use serde::{Deserialize, Serialize};
use torque_stats::percentile;
use torque_telemetry::recording::VramReading;
use torque_telemetry::FrameRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bottleneck {
    CpuBound,
    GpuBound,
    VramBound,
    PacingBound,
    /// Neither processor saturated and pacing steady: a frame cap or sync
    /// limits the rate. Tweaks that add throughput cannot help here.
    FrameLimited,
    Undetermined,
}

impl Bottleneck {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "cpu_bound" => Self::CpuBound,
            "gpu_bound" => Self::GpuBound,
            "vram_bound" => Self::VramBound,
            "pacing_bound" => Self::PacingBound,
            "frame_limited" => Self::FrameLimited,
            "undetermined" => Self::Undetermined,
            _ => return None,
        })
    }

    pub const DETERMINED: [Bottleneck; 5] = [
        Self::CpuBound,
        Self::GpuBound,
        Self::VramBound,
        Self::PacingBound,
        Self::FrameLimited,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct RadarInput<'a> {
    pub frames: &'a [FrameRecord],
    /// Target-process VRAM, if a verified source exists (none on Windows yet).
    pub vram: Option<VramReading>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RadarFeatures {
    pub frames_used: usize,
    pub known_fraction: f64,
    pub median_gpu_ratio: Option<f64>,
    pub median_cpu_ratio: Option<f64>,
    pub frame_time_cv: f64,
    pub p99_over_p50: f64,
    pub vram_ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadarResult {
    pub label: Bottleneck,
    /// Share of individually classifiable frames whose per-frame label agrees
    /// with the window label (0 when not applicable).
    pub confidence: f64,
    pub features: Option<RadarFeatures>,
    /// Plain statements of which feature crossed which threshold.
    pub reasons: Vec<String>,
    /// True when frames were filtered to rendered (Application) frames.
    pub rendered_frames_only: bool,
    pub thresholds: ThresholdStatus,
    /// Checks that could not run (e.g. "vram: no verified source").
    pub not_evaluated: Vec<String>,
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    percentile(&v, 50.0).ok()
}

/// Per-frame label using only the processor ratios (pacing and VRAM are
/// window properties).
fn frame_label(g: f64, c: f64, t: &RadarThresholds) -> Bottleneck {
    if g >= t.gpu_bound_busy_ratio {
        Bottleneck::GpuBound
    } else if c >= t.cpu_bound_busy_ratio {
        Bottleneck::CpuBound
    } else if g <= t.limited_max_busy_ratio && c <= t.limited_max_busy_ratio {
        Bottleneck::FrameLimited
    } else {
        Bottleneck::Undetermined
    }
}

fn undetermined(
    reason: String,
    status: ThresholdStatus,
    rendered_only: bool,
    f: Option<RadarFeatures>,
) -> RadarResult {
    RadarResult {
        label: Bottleneck::Undetermined,
        confidence: 0.0,
        features: f,
        reasons: vec![reason],
        rendered_frames_only: rendered_only,
        thresholds: status,
        not_evaluated: Vec::new(),
    }
}

/// Pure classification of one window.
pub fn classify(
    input: &RadarInput<'_>,
    t: &RadarThresholds,
    status: ThresholdStatus,
) -> RadarResult {
    // Use rendered frames when frame type is tracked; generated frames would
    // distort CPU/GPU busy ratios.
    let tracked = input.frames.iter().any(|f| f.is_rendered().is_some());
    let frames: Vec<&FrameRecord> = if tracked {
        input
            .frames
            .iter()
            .filter(|f| f.is_rendered() == Some(true))
            .collect()
    } else {
        input.frames.iter().collect()
    };
    if (frames.len() as f64) < t.min_frames {
        return undetermined(
            format!("only {} frames; need {}", frames.len(), t.min_frames),
            status,
            tracked,
            None,
        );
    }
    let mut ft: Vec<f64> = frames.iter().map(|f| f.ms_between_presents).collect();
    let n = ft.len() as f64;
    let mean = ft.iter().sum::<f64>() / n;
    let var = ft.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    ft.sort_by(f64::total_cmp);
    let p50 = percentile(&ft, 50.0).unwrap_or(f64::NAN);
    let p99 = percentile(&ft, 99.0).unwrap_or(f64::NAN);
    let pairs: Vec<(f64, f64)> = frames
        .iter()
        .filter_map(|f| match (f.gpu_busy_ms, f.cpu_busy_ms) {
            (Some(g), Some(c)) => Some((g / f.ms_between_presents, c / f.ms_between_presents)),
            _ => None,
        })
        .collect();
    let vram_ratio = input
        .vram
        .filter(|v| v.budget_bytes > 0)
        .map(|v| v.usage_bytes as f64 / v.budget_bytes as f64);
    let features = RadarFeatures {
        frames_used: frames.len(),
        known_fraction: pairs.len() as f64 / n,
        median_gpu_ratio: median(pairs.iter().map(|p| p.0).collect()),
        median_cpu_ratio: median(pairs.iter().map(|p| p.1).collect()),
        frame_time_cv: if mean > 0.0 {
            var.sqrt() / mean
        } else {
            f64::NAN
        },
        p99_over_p50: p99 / p50,
        vram_ratio,
    };
    let mut not_evaluated = Vec::new();
    if vram_ratio.is_none() {
        not_evaluated.push("vram: no verified per-process VRAM source for this capture".to_owned());
    }
    if features.known_fraction < t.min_known_fraction {
        let mut r = undetermined(
            format!(
                "CPU/GPU busy known for {:.0}% of frames; need {:.0}%",
                features.known_fraction * 100.0,
                t.min_known_fraction * 100.0
            ),
            status,
            tracked,
            Some(features),
        );
        r.not_evaluated = not_evaluated;
        return r;
    }
    let (Some(g), Some(c)) = (features.median_gpu_ratio, features.median_cpu_ratio) else {
        return undetermined(
            "no frames with CPU and GPU busy".into(),
            status,
            tracked,
            Some(features),
        );
    };
    let poor_pacing =
        features.frame_time_cv >= t.pacing_cv || features.p99_over_p50 >= t.pacing_p99_over_p50;
    let mut reasons = Vec::new();
    let label = if vram_ratio.is_some_and(|v| v >= t.vram_usage_over_budget) {
        reasons.push(format!(
            "VRAM usage/budget {:.2} >= {:.2}",
            vram_ratio.unwrap_or_default(),
            t.vram_usage_over_budget
        ));
        Bottleneck::VramBound
    } else if g >= t.gpu_bound_busy_ratio {
        reasons.push(format!(
            "median GPU busy/frame {g:.2} >= {:.2}",
            t.gpu_bound_busy_ratio
        ));
        Bottleneck::GpuBound
    } else if c >= t.cpu_bound_busy_ratio {
        reasons.push(format!(
            "median CPU busy/frame {c:.2} >= {:.2} while GPU {g:.2} < {:.2}",
            t.cpu_bound_busy_ratio, t.gpu_bound_busy_ratio
        ));
        Bottleneck::CpuBound
    } else if poor_pacing {
        reasons.push(format!(
            "neither processor saturated (GPU {g:.2}, CPU {c:.2}) and pacing is poor (CV {:.2}, P99/P50 {:.2})",
            features.frame_time_cv, features.p99_over_p50
        ));
        Bottleneck::PacingBound
    } else if g <= t.limited_max_busy_ratio && c <= t.limited_max_busy_ratio {
        reasons.push(format!(
            "GPU {g:.2} and CPU {c:.2} both <= {:.2} with steady pacing: a cap or sync limits the rate",
            t.limited_max_busy_ratio
        ));
        Bottleneck::FrameLimited
    } else {
        reasons.push(format!("GPU {g:.2} and CPU {c:.2} fall between thresholds"));
        Bottleneck::Undetermined
    };
    let confidence = match label {
        Bottleneck::GpuBound | Bottleneck::CpuBound | Bottleneck::FrameLimited => {
            pairs
                .iter()
                .filter(|(g, c)| frame_label(*g, *c, t) == label)
                .count() as f64
                / pairs.len() as f64
        }
        // Window-level properties: confidence is the share of frames with data.
        Bottleneck::VramBound | Bottleneck::PacingBound => features.known_fraction,
        Bottleneck::Undetermined => 0.0,
    };
    RadarResult {
        label,
        confidence,
        features: Some(features),
        reasons,
        rendered_frames_only: tracked,
        thresholds: status,
        not_evaluated,
    }
}
