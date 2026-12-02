use crate::design::{Arm, Design, Metric};
use crate::runner::{FrameScope, RunLog, ThermalControl};
use serde::{Deserialize, Serialize};
use torque_stats::{holm_adjust, paired_analysis, Direction, PairedResult, Verdict};
use torque_telemetry::recording::Provenance;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricOutcome {
    pub metric: Metric,
    pub result: PairedResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum GuardOutcome {
    Ok {
        metric: Metric,
        worsening_percent: f64,
    },
    Violated {
        metric: Metric,
        worsening_percent: f64,
        tolerance_percent: f64,
    },
    /// The metric was missing from some run (e.g. no temperature source).
    NotEvaluated { metric: Metric },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalVerdict {
    /// Primary CI excludes zero in the good direction, Holm-adjusted p ≤ α,
    /// no guard violated, no crash in the treatment arm.
    Proven,
    /// CI includes zero. A first-class result (A2.6).
    NoMeasurableGain,
    Regression,
    /// Primary improved but a guard metric or stability failed.
    BlockedByGuard,
    /// Primary improved but did not survive the multiple-comparison correction.
    NotSignificantAfterCorrection,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub experiment_id: String,
    pub feature_id: String,
    pub scene: String,
    pub provenance: Provenance,
    pub primary: MetricOutcome,
    pub guards: Vec<GuardOutcome>,
    pub treatment_crashes: usize,
    pub baseline_crashes: usize,
    pub thermal: ThermalControl,
    pub frame_scope: FrameScope,
    pub low_definition_label: String,
    pub blocks: usize,
    /// Holm-adjusted p for the primary metric, set by `finalize`.
    pub holm_adjusted_p: Option<f64>,
    pub verdict: FinalVerdict,
    /// One PC (C5): results do not generalize to other machines.
    pub generalization: String,
}

/// Per block: mean of A runs vs mean of B runs for `metric`.
fn block_pairs(log: &RunLog, metric: Metric) -> Option<Vec<(f64, f64)>> {
    let blocks = log.runs.iter().map(|r| r.block).max()? + 1;
    (0..blocks)
        .map(|b| {
            let mean = |arm| {
                let v: Vec<f64> = log
                    .runs
                    .iter()
                    .filter(|r| r.block == b && r.arm == arm)
                    .map(|r| r.values.get(&metric).copied())
                    .collect::<Option<Vec<_>>>()?;
                (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
            };
            Some((mean(Arm::A)?, mean(Arm::B)?))
        })
        .collect()
}

fn worsening_percent(r: &PairedResult) -> f64 {
    let rel = r.relative_difference.unwrap_or(0.0) * 100.0;
    match r.direction {
        Direction::HigherIsBetter => -rel,
        Direction::LowerIsBetter => rel,
    }
}

/// Analyses one feature's run log. The verdict is provisional until
/// [`finalize`] applies Holm across every feature tested together.
pub fn analyse(design: &Design, log: &RunLog, provenance: Provenance) -> Result<Receipt, String> {
    let pairs = block_pairs(log, design.primary).ok_or("primary metric missing from a run")?;
    let primary = MetricOutcome {
        metric: design.primary,
        result: paired_analysis(&pairs, design.primary.direction(), &design.bootstrap)
            .map_err(|e| e.to_string())?,
    };
    let guards: Vec<GuardOutcome> = design
        .guards
        .iter()
        .map(|g| {
            match block_pairs(log, g.metric)
                .and_then(|p| paired_analysis(&p, g.metric.direction(), &design.bootstrap).ok())
            {
                None => GuardOutcome::NotEvaluated { metric: g.metric },
                Some(r) => {
                    let w = worsening_percent(&r);
                    if w > g.tolerance_percent {
                        GuardOutcome::Violated {
                            metric: g.metric,
                            worsening_percent: w,
                            tolerance_percent: g.tolerance_percent,
                        }
                    } else {
                        GuardOutcome::Ok {
                            metric: g.metric,
                            worsening_percent: w,
                        }
                    }
                }
            }
        })
        .collect();
    let treatment_crashes = log
        .runs
        .iter()
        .filter(|r| r.arm == Arm::B && r.crashed)
        .count();
    let baseline_crashes = log
        .runs
        .iter()
        .filter(|r| r.arm == Arm::A && r.crashed)
        .count();
    let verdict = match primary.result.verdict {
        Verdict::NoMeasurableChange => FinalVerdict::NoMeasurableGain,
        Verdict::Regression => FinalVerdict::Regression,
        Verdict::Improvement
            if treatment_crashes > 0
                || guards
                    .iter()
                    .any(|g| matches!(g, GuardOutcome::Violated { .. })) =>
        {
            FinalVerdict::BlockedByGuard
        }
        Verdict::Improvement => FinalVerdict::Proven,
    };
    Ok(Receipt {
        experiment_id: design.experiment_id.clone(),
        feature_id: design.feature_id.clone(),
        scene: design.scene.clone(),
        provenance,
        primary,
        guards,
        treatment_crashes,
        baseline_crashes,
        thermal: log.thermal,
        frame_scope: log.frame_scope,
        low_definition_label: design.low_definition.label().into(),
        blocks: pairs.len(),
        holm_adjusted_p: None,
        verdict,
        generalization: "measured on one machine; other machines unknown".into(),
    })
}

/// Holm across every feature tested in the same session (A7.3). A provisional
/// `Proven` whose adjusted p exceeds α becomes `NotSignificantAfterCorrection`.
pub fn finalize(receipts: &mut [Receipt], alpha: f64) -> Result<(), String> {
    let ps: Vec<f64> = receipts.iter().map(|r| r.primary.result.p_value).collect();
    let h = holm_adjust(&ps, alpha).map_err(|e| e.to_string())?;
    for (r, (adj, reject)) in receipts.iter_mut().zip(h.adjusted.iter().zip(&h.reject)) {
        r.holm_adjusted_p = Some(*adj);
        if r.verdict == FinalVerdict::Proven && !reject {
            r.verdict = FinalVerdict::NotSignificantAfterCorrection;
        }
    }
    Ok(())
}
