//! Regression Radar: after a Windows, driver or game update, compare the
//! mini-benchmark runs before and after (unpaired bootstrap). A regression is
//! reported only when the CI excludes zero in the bad direction by more than
//! the tolerance.

use serde::{Deserialize, Serialize};
use torque_stats::{bootstrap_diff_ci, BootstrapConfig, ConfidenceInterval};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateEvent {
    pub what: String,
    pub from_version: String,
    pub to_version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegressionVerdict {
    Regression,
    Improvement,
    NoMeasurableChange,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegressionReport {
    pub update: UpdateEvent,
    pub mean_before: f64,
    pub mean_after: f64,
    /// CI of (after − before), FPS.
    pub ci: ConfidenceInterval,
    pub verdict: RegressionVerdict,
    /// Suggested next steps (localization keys); never automatic.
    pub suggestions: Vec<String>,
}

/// `before`/`after` are per-run average FPS (higher is better).
pub fn regression_radar(
    update: UpdateEvent,
    before: &[f64],
    after: &[f64],
    tolerance_percent: f64,
    cfg: &BootstrapConfig,
) -> Result<RegressionReport, String> {
    let ci = bootstrap_diff_ci(before, after, cfg).map_err(|e| e.to_string())?;
    let mb = before.iter().sum::<f64>() / before.len() as f64;
    let ma = after.iter().sum::<f64>() / after.len() as f64;
    let tol = mb * tolerance_percent / 100.0;
    let verdict = if ci.upper < -tol {
        RegressionVerdict::Regression
    } else if ci.lower > tol {
        RegressionVerdict::Improvement
    } else {
        RegressionVerdict::NoMeasurableChange
    };
    let suggestions = if verdict == RegressionVerdict::Regression {
        vec![
            "advice.regression.retest_torque_changes".into(),
            "advice.regression.driver_notes".into(),
        ]
    } else {
        Vec::new()
    };
    Ok(RegressionReport {
        update,
        mean_before: mb,
        mean_after: ma,
        ci,
        verdict,
        suggestions,
    })
}
