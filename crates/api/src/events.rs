use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Progress is either a real fraction reported by the backend or honestly
/// indeterminate (E3: no fake progress).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Progress {
    Fraction(f64),
    Indeterminate,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("progress fraction must be finite and within [0, 1]")]
pub struct ProgressError;

impl Progress {
    pub fn fraction(f: f64) -> Result<Self, ProgressError> {
        if f.is_finite() && (0.0..=1.0).contains(&f) {
            Ok(Self::Fraction(f))
        } else {
            Err(ProgressError)
        }
    }

    /// Validates a deserialized value (serde does not run constructors).
    pub fn validate(&self) -> Result<(), ProgressError> {
        match *self {
            Self::Fraction(f) => Self::fraction(f).map(|_| ()),
            Self::Indeterminate => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Advisory,
    Warning,
    Critical,
}

/// Whether data came from real hardware or the simulator (E6: simulated data
/// is always labeled and can never appear in a Rig Report).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    Real,
    Simulated,
}

/// E6 "every finding and action includes" fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub id: String,
    pub severity: Severity,
    /// Localization key for the plain-language explanation; the UI resolves it.
    pub why_key: String,
    #[serde(default)]
    pub why_args: serde_json::Map<String, serde_json::Value>,
    pub evidence_refs: Vec<String>,
    /// "safe" | "overlay" | "hook" | "lab"
    pub tier: String,
    /// "R0".."R3"
    pub risk_class: String,
    pub reversible: bool,
    pub undo_token: Option<String>,
    pub claims_allowed: Vec<String>,
    /// 0..=1, or null when no confidence model exists for this finding.
    pub confidence: Option<f64>,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActuatorPhase {
    Applied,
    Verified,
    Reverted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExperimentPhase {
    RunStarted,
    Sample,
    CiUpdated,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanPhase {
    Quarantined,
    Restored,
    Purged,
}

/// Server-push events (E6). Every variant carries `provenance`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    ServiceState {
        safe_mode: bool,
        session_open: bool,
        active_txns: u64,
        provenance: Provenance,
    },
    ScanProgress {
        phase: String,
        progress: Progress,
        provenance: Provenance,
    },
    FindingCreated {
        finding: Finding,
    },
    Actuator {
        phase: ActuatorPhase,
        txn_id: u64,
        actuator_id: String,
        undo_token: String,
        provenance: Provenance,
    },
    Experiment {
        phase: ExperimentPhase,
        experiment_id: String,
        payload: serde_json::Value,
        provenance: Provenance,
    },
    /// Downsampled server-side. Rendered frame time only; generated frames are
    /// a separate, labeled field.
    TelemetryFrameSample {
        t_ms: u64,
        rendered_frame_time_ms: f64,
        displayed_frame_time_ms: Option<f64>,
        provenance: Provenance,
    },
    Clean {
        phase: CleanPhase,
        item_count: u64,
        bytes: u64,
        provenance: Provenance,
    },
    LedgerEntry {
        txn_id: u64,
        what_key: String,
        at_unix_ms: u64,
        undo_token: Option<String>,
        provenance: Provenance,
    },
    KillswitchNotice {
        feature_id: String,
        message_key: String,
    },
    LicenseState {
        state: String,
    },
}
