use crate::manifest::{FeatureManifest, Stage};
use torque_capability::GateDecision;
use torque_killswitch::KillState;

/// Where the product is running. Each mode admits features from a minimum stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMode {
    /// Simulator / UI development: every stage, everything labeled SIMULATED.
    Simulator,
    /// Owner lab machines.
    Lab,
    /// Opt-in beta ring.
    Beta,
    /// General availability.
    General,
}

impl RuntimeMode {
    fn minimum_stage(self) -> Stage {
        match self {
            Self::Simulator => Stage::Draft,
            Self::Lab => Stage::Lab,
            Self::Beta => Stage::Beta,
            Self::General => Stage::Ga,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureDecision {
    Run,
    /// Findings and guidance only; no actuators (C5 "not yet verified on your
    /// hardware class").
    AdvisoryOnly {
        reason: String,
    },
    Off {
        reasons: Vec<String>,
    },
}

/// Pure composition of every gate. Order of severity: kill switch and stage
/// first (they switch the feature off), then the capability/verification gate.
pub fn decide(
    manifest: &FeatureManifest,
    mode: RuntimeMode,
    capability_gate: &GateDecision,
    kill: KillState,
) -> FeatureDecision {
    let mut reasons = Vec::new();
    if kill != KillState::Enabled {
        reasons.push(format!("kill switch: {kill:?}"));
    }
    if manifest.status < mode.minimum_stage() {
        reasons.push(format!(
            "stage {:?} is below {:?} required in {mode:?} mode",
            manifest.status,
            mode.minimum_stage()
        ));
    }
    match capability_gate {
        GateDecision::Disabled {
            unmet,
            unverified_classes,
        } => {
            reasons.push(format!(
                "capabilities unmet: {unmet:?}; unverified: {unverified_classes:?}"
            ));
        }
        GateDecision::AdvisoryOnly { unverified_classes } if reasons.is_empty() => {
            return FeatureDecision::AdvisoryOnly {
                reason: format!("not yet verified on hardware classes {unverified_classes:?}"),
            };
        }
        _ => {}
    }
    if reasons.is_empty() {
        FeatureDecision::Run
    } else {
        FeatureDecision::Off { reasons }
    }
}

/// One step at a time; stages cannot be skipped (D3.5).
pub fn promote(current: Stage, to: Stage) -> Result<Stage, String> {
    match current.next() {
        Some(n) if n == to => Ok(to),
        _ => Err(format!(
            "cannot promote {current:?} to {to:?}: stages cannot be skipped"
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObservedRates {
    pub revert_rate: f64,
    pub regression_rate: f64,
    /// Number of sessions the rates were computed from.
    pub sessions: u64,
}

/// Automatic demotion (D3.5): one stage down when a threshold is crossed.
/// With no thresholds set, nothing is demoted automatically (validation keeps
/// such features at lab or below).
pub fn should_demote(manifest: &FeatureManifest, observed: &ObservedRates) -> Option<Stage> {
    if manifest.status <= Stage::Draft || observed.sessions == 0 {
        return None;
    }
    let crossed = manifest
        .demotion
        .max_revert_rate
        .is_some_and(|t| observed.revert_rate >= t)
        || manifest
            .demotion
            .max_regression_rate
            .is_some_and(|t| observed.regression_rate >= t);
    if !crossed {
        return None;
    }
    let i = Stage::ORDER.iter().position(|s| *s == manifest.status)?;
    Stage::ORDER.get(i.checked_sub(1)?).copied()
}
