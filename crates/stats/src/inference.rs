use crate::frames::{kahan_sum, percentile, StatsError};
use crate::rng::SplitMix64;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    HigherIsBetter,
    LowerIsBetter,
}

/// Bootstrap settings. The defaults are starting points only; the run count
/// must be calibrated from measured run-to-run variance (A7.3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BootstrapConfig {
    pub resamples: u32,
    /// Two-sided confidence level, e.g. 0.95.
    pub confidence: f64,
    pub seed: u64,
}

impl Default for BootstrapConfig {
    fn default() -> Self {
        Self {
            resamples: 10_000,
            confidence: 0.95,
            seed: 0x7_0E0E,
        }
    }
}

impl BootstrapConfig {
    fn validate(&self) -> Result<(), StatsError> {
        if self.resamples < 100 {
            return Err(StatsError::BadParameter("resamples must be >= 100"));
        }
        if !(self.confidence > 0.5 && self.confidence < 1.0) {
            return Err(StatsError::BadParameter("confidence must be in (0.5, 1)"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceInterval {
    pub lower: f64,
    pub upper: f64,
    pub confidence: f64,
    pub method: CiMethod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiMethod {
    /// Percentile bootstrap of the mean. Known to under-cover for very small n.
    PercentileBootstrap,
}

impl ConfidenceInterval {
    pub fn contains_zero(&self) -> bool {
        self.lower <= 0.0 && self.upper >= 0.0
    }
}

fn check_finite(values: &[f64]) -> Result<(), StatsError> {
    match values.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        Some((index, &value)) => Err(StatsError::NonFinite { index, value }),
        None => Ok(()),
    }
}

fn mean(values: &[f64]) -> f64 {
    kahan_sum(values) / values.len() as f64
}

fn bootstrap_means(values: &[f64], cfg: &BootstrapConfig) -> Vec<f64> {
    let mut rng = SplitMix64::new(cfg.seed);
    let n = values.len();
    let mut means = Vec::with_capacity(cfg.resamples as usize);
    let mut buf = vec![0.0; n];
    for _ in 0..cfg.resamples {
        for slot in buf.iter_mut() {
            *slot = values[rng.below(n as u64) as usize];
        }
        means.push(mean(&buf));
    }
    means.sort_by(f64::total_cmp);
    means
}

/// Percentile-bootstrap CI for the mean of `values`.
pub fn bootstrap_mean_ci(
    values: &[f64],
    cfg: &BootstrapConfig,
) -> Result<ConfidenceInterval, StatsError> {
    cfg.validate()?;
    if values.len() < 2 {
        return Err(StatsError::TooFewSamples {
            needed: 2,
            have: values.len(),
        });
    }
    check_finite(values)?;
    let means = bootstrap_means(values, cfg);
    let alpha = 1.0 - cfg.confidence;
    Ok(ConfidenceInterval {
        lower: percentile(&means, 100.0 * alpha / 2.0)?,
        upper: percentile(&means, 100.0 * (1.0 - alpha / 2.0))?,
        confidence: cfg.confidence,
        method: CiMethod::PercentileBootstrap,
    })
}

/// Two-sided bootstrap p-value for H0: mean = 0. The sample is shifted to mean
/// zero, resampled, and p = (1 + #{|mean*| >= |observed|}) / (1 + B).
pub fn bootstrap_p_value(values: &[f64], cfg: &BootstrapConfig) -> Result<f64, StatsError> {
    cfg.validate()?;
    if values.len() < 2 {
        return Err(StatsError::TooFewSamples {
            needed: 2,
            have: values.len(),
        });
    }
    check_finite(values)?;
    let observed = mean(values);
    let centered: Vec<f64> = values.iter().map(|v| v - observed).collect();
    let null_means = bootstrap_means(&centered, cfg);
    let extreme = null_means
        .iter()
        .filter(|m| m.abs() >= observed.abs())
        .count();
    Ok((1 + extreme) as f64 / (1 + null_means.len()) as f64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// CI excludes zero in the good direction.
    Improvement,
    /// CI excludes zero in the bad direction.
    Regression,
    /// CI includes zero. A first-class, valid result.
    NoMeasurableChange,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedResult {
    pub pairs: usize,
    pub mean_baseline: f64,
    pub mean_treatment: f64,
    /// Mean of (treatment - baseline).
    pub mean_difference: f64,
    /// mean_difference / mean_baseline; `None` when the baseline mean is 0.
    pub relative_difference: Option<f64>,
    pub ci: ConfidenceInterval,
    pub p_value: f64,
    pub direction: Direction,
    pub verdict: Verdict,
}

/// Paired analysis over interleaved blocks: `pairs[i] = (baseline_i, treatment_i)`
/// measured in the same block (e.g. one ABBA block's per-arm means).
pub fn paired_analysis(
    pairs: &[(f64, f64)],
    direction: Direction,
    cfg: &BootstrapConfig,
) -> Result<PairedResult, StatsError> {
    let diffs: Vec<f64> = pairs.iter().map(|(a, b)| b - a).collect();
    let ci = bootstrap_mean_ci(&diffs, cfg)?;
    let p_value = bootstrap_p_value(&diffs, cfg)?;
    let baselines: Vec<f64> = pairs.iter().map(|p| p.0).collect();
    let treatments: Vec<f64> = pairs.iter().map(|p| p.1).collect();
    check_finite(&baselines)?;
    check_finite(&treatments)?;
    let mean_baseline = mean(&baselines);
    let mean_difference = mean(&diffs);
    let verdict = if ci.contains_zero() {
        Verdict::NoMeasurableChange
    } else {
        let positive = ci.lower > 0.0;
        match (direction, positive) {
            (Direction::HigherIsBetter, true) | (Direction::LowerIsBetter, false) => {
                Verdict::Improvement
            }
            _ => Verdict::Regression,
        }
    };
    Ok(PairedResult {
        pairs: pairs.len(),
        mean_baseline,
        mean_treatment: mean(&treatments),
        mean_difference,
        relative_difference: (mean_baseline != 0.0).then(|| mean_difference / mean_baseline),
        ci,
        p_value,
        direction,
        verdict,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HolmResult {
    /// Holm-adjusted p-values, in the caller's original order, capped at 1.
    pub adjusted: Vec<f64>,
    pub reject: Vec<bool>,
    pub alpha: f64,
}

/// Holm-Bonferroni step-down: sort ascending, adj_(i) = max_{j<=i} min(1, (m - j + 1)·p_(j)).
pub fn holm_adjust(p_values: &[f64], alpha: f64) -> Result<HolmResult, StatsError> {
    if !(alpha > 0.0 && alpha < 1.0) {
        return Err(StatsError::BadParameter("alpha must be in (0, 1)"));
    }
    if let Some((index, &value)) = p_values
        .iter()
        .enumerate()
        .find(|(_, p)| !(p.is_finite() && (0.0..=1.0).contains(*p)))
    {
        return Err(StatsError::NonFinite { index, value });
    }
    let m = p_values.len();
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| p_values[a].total_cmp(&p_values[b]));
    let mut adjusted = vec![0.0; m];
    let mut running_max: f64 = 0.0;
    for (rank, &idx) in order.iter().enumerate() {
        let adj = ((m - rank) as f64 * p_values[idx]).min(1.0);
        running_max = running_max.max(adj);
        adjusted[idx] = running_max;
    }
    let reject = adjusted.iter().map(|&p| p <= alpha).collect();
    Ok(HolmResult {
        adjusted,
        reject,
        alpha,
    })
}

/// Flags (never removes) values whose robust z-score |x - median| / (1.4826·MAD)
/// exceeds `threshold`. Excluding a flagged run is a pre-registered decision made
/// by the experiment engine, recorded in the receipt. Individual frame-time
/// spikes are signal (stutter), not outliers, and must not be passed here.
/// Returns all-false when MAD is 0 (no robust scale available).
pub fn mad_flags(values: &[f64], threshold: f64) -> Result<Vec<bool>, StatsError> {
    if values.is_empty() {
        return Err(StatsError::Empty);
    }
    if !(threshold.is_finite() && threshold > 0.0) {
        return Err(StatsError::BadParameter("threshold must be positive"));
    }
    check_finite(values)?;
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = percentile(&sorted, 50.0)?;
    let mut dev: Vec<f64> = values.iter().map(|v| (v - median).abs()).collect();
    dev.sort_by(f64::total_cmp);
    let mad = percentile(&dev, 50.0)?;
    if mad == 0.0 {
        return Ok(vec![false; values.len()]);
    }
    let scale = 1.4826 * mad;
    Ok(values
        .iter()
        .map(|v| (v - median).abs() / scale > threshold)
        .collect())
}

/// Percentile-bootstrap CI for mean(b) − mean(a) with *independent*
/// resampling of each group (unpaired samples, e.g. runs before and after a
/// driver update). Same quantile rule as `bootstrap_mean_ci`.
pub fn bootstrap_diff_ci(
    a: &[f64],
    b: &[f64],
    cfg: &BootstrapConfig,
) -> Result<ConfidenceInterval, StatsError> {
    cfg.validate()?;
    for g in [a, b] {
        if g.len() < 2 {
            return Err(StatsError::TooFewSamples {
                needed: 2,
                have: g.len(),
            });
        }
        check_finite(g)?;
    }
    let mut rng = SplitMix64::new(cfg.seed);
    let mut diffs = Vec::with_capacity(cfg.resamples as usize);
    let resample_mean = |g: &[f64], rng: &mut SplitMix64| {
        let s: f64 = (0..g.len())
            .map(|_| g[rng.below(g.len() as u64) as usize])
            .sum();
        s / g.len() as f64
    };
    for _ in 0..cfg.resamples {
        let ma = resample_mean(a, &mut rng);
        let mb = resample_mean(b, &mut rng);
        diffs.push(mb - ma);
    }
    diffs.sort_by(f64::total_cmp);
    let alpha = 1.0 - cfg.confidence;
    Ok(ConfidenceInterval {
        lower: percentile(&diffs, 100.0 * alpha / 2.0)?,
        upper: percentile(&diffs, 100.0 * (1.0 - alpha / 2.0))?,
        confidence: cfg.confidence,
        method: CiMethod::PercentileBootstrap,
    })
}
