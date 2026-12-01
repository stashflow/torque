use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Error)]
pub enum StatsError {
    #[error("no samples")]
    Empty,
    #[error("sample {index} is not a finite positive frame time: {value}")]
    InvalidFrameTime { index: usize, value: f64 },
    #[error("sample {index} is not finite: {value}")]
    NonFinite { index: usize, value: f64 },
    #[error("percentile {0} is outside [0, 100]")]
    BadPercentile(f64),
    #[error("need at least {needed} samples, have {have}")]
    TooFewSamples { needed: usize, have: usize },
    #[error("parameter out of range: {0}")]
    BadParameter(&'static str),
}

/// The interpolation rule used by [`percentile`]; shown next to every result.
pub const PERCENTILE_METHOD: &str =
    "linear interpolation between closest ranks (Hyndman-Fan type 7)";

/// Percentile `p` in [0, 100] of `sorted` (ascending, non-empty, finite), using
/// Hyndman-Fan type 7: h = (n-1)·p/100, result = x[floor h] + (h - floor h)·(x[floor h + 1] - x[floor h]).
pub fn percentile(sorted: &[f64], p: f64) -> Result<f64, StatsError> {
    if sorted.is_empty() {
        return Err(StatsError::Empty);
    }
    if !(0.0..=100.0).contains(&p) {
        return Err(StatsError::BadPercentile(p));
    }
    let h = (sorted.len() - 1) as f64 * p / 100.0;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    Ok(sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo]))
}

/// The two common "1% low" definitions. Both are always labeled in output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LowDefinition {
    /// FPS = 1000 / (frame time at percentile 100 - x), type-7 interpolation.
    PercentileFrameTime,
    /// FPS = 1000 · k / Σ(slowest k frame times), k = ceil(n · x / 100).
    /// Equivalent to frames per second over the time spent in the slowest x%.
    MeanOfSlowest,
}

impl LowDefinition {
    pub fn label(self) -> &'static str {
        match self {
            Self::PercentileFrameTime => "FPS at the 99th/99.9th-percentile frame time",
            Self::MeanOfSlowest => "FPS over the slowest 1%/0.1% of frames (time-weighted)",
        }
    }
}

/// Validated rendered frame times in milliseconds, in capture order.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameTimes {
    in_order: Vec<f64>,
    sorted: Vec<f64>,
}

impl FrameTimes {
    pub fn new(ms: Vec<f64>) -> Result<Self, StatsError> {
        if ms.is_empty() {
            return Err(StatsError::Empty);
        }
        if let Some((index, &value)) = ms
            .iter()
            .enumerate()
            .find(|(_, v)| !(v.is_finite() && **v > 0.0))
        {
            return Err(StatsError::InvalidFrameTime { index, value });
        }
        let mut sorted = ms.clone();
        sorted.sort_by(f64::total_cmp);
        Ok(Self {
            in_order: ms,
            sorted,
        })
    }

    pub fn len(&self) -> usize {
        self.in_order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.in_order.is_empty()
    }

    pub fn as_slice(&self) -> &[f64] {
        &self.in_order
    }

    pub fn total_ms(&self) -> f64 {
        kahan_sum(&self.in_order)
    }

    /// Average rendered FPS = frames / elapsed time = 1000 · n / Σ t.
    /// (Not the mean of per-frame FPS, which overweights fast frames.)
    pub fn average_fps(&self) -> f64 {
        1000.0 * self.len() as f64 / self.total_ms()
    }

    pub fn mean_frame_time(&self) -> f64 {
        self.total_ms() / self.len() as f64
    }

    /// Population variance of frame time, ms² (Welford).
    pub fn frame_time_variance(&self) -> f64 {
        let mut mean = 0.0;
        let mut m2 = 0.0;
        for (i, &x) in self.in_order.iter().enumerate() {
            let delta = x - mean;
            mean += delta / (i + 1) as f64;
            m2 += delta * (x - mean);
        }
        m2 / self.len() as f64
    }

    pub fn frame_time_percentile(&self, p: f64) -> Result<f64, StatsError> {
        percentile(&self.sorted, p)
    }

    /// "x% low" FPS (x = 1.0 for 1% low, 0.1 for 0.1% low).
    pub fn low_fps(&self, x_percent: f64, def: LowDefinition) -> Result<f64, StatsError> {
        if !(x_percent > 0.0 && x_percent <= 100.0) {
            return Err(StatsError::BadParameter("x_percent must be in (0, 100]"));
        }
        match def {
            LowDefinition::PercentileFrameTime => {
                Ok(1000.0 / self.frame_time_percentile(100.0 - x_percent)?)
            }
            LowDefinition::MeanOfSlowest => {
                let n = self.len();
                let k = ((n as f64 * x_percent / 100.0).ceil() as usize).clamp(1, n);
                let slowest = &self.sorted[n - k..];
                Ok(1000.0 * k as f64 / kahan_sum(slowest))
            }
        }
    }

    /// Mean absolute difference between consecutive frame times, ms. A simple
    /// pacing-consistency indicator, insensitive to overall frame rate drift.
    pub fn mean_successive_delta(&self) -> Option<f64> {
        if self.len() < 2 {
            return None;
        }
        let diffs: Vec<f64> = self
            .in_order
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .collect();
        Some(kahan_sum(&diffs) / diffs.len() as f64)
    }

    pub fn summary(&self, def: LowDefinition) -> Result<FrameSummary, StatsError> {
        Ok(FrameSummary {
            frames: self.len(),
            low_definition: def,
            average_fps: self.average_fps(),
            low_1_fps: self.low_fps(1.0, def)?,
            low_0_1_fps: self.low_fps(0.1, def)?,
            frame_time_p50_ms: self.frame_time_percentile(50.0)?,
            frame_time_p99_ms: self.frame_time_percentile(99.0)?,
            frame_time_variance_ms2: self.frame_time_variance(),
        })
    }
}

/// Per-run summary of rendered frames. Displayed (generated) FPS never goes here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameSummary {
    pub frames: usize,
    pub low_definition: LowDefinition,
    pub average_fps: f64,
    pub low_1_fps: f64,
    pub low_0_1_fps: f64,
    pub frame_time_p50_ms: f64,
    pub frame_time_p99_ms: f64,
    pub frame_time_variance_ms2: f64,
}

pub(crate) fn kahan_sum(xs: &[f64]) -> f64 {
    let mut sum = 0.0;
    let mut c = 0.0;
    for &x in xs {
        let y = x - c;
        let t = sum + y;
        c = (t - sum) - y;
        sum = t;
    }
    sum
}
