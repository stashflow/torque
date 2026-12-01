use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use torque_capability::Capability;
use torque_policy::claims::Claim;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierName {
    Safe,
    Overlay,
    Hook,
    Lab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Risk {
    R0,
    R1,
    R2,
    R3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtectedTitlePolicy {
    Allowed,
    Blocked,
    OptIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionPoint {
    Probe,
    Analyzer,
    Advisor,
    Actuator,
    RulePack,
    ScenePack,
    SettingsAdapter,
}

/// Promotion pipeline (D3.5), in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Draft,
    Simulated,
    Lab,
    Beta,
    Ga,
}

impl Stage {
    pub const ORDER: [Stage; 5] = [
        Stage::Draft,
        Stage::Simulated,
        Stage::Lab,
        Stage::Beta,
        Stage::Ga,
    ];

    pub fn next(self) -> Option<Stage> {
        Self::ORDER
            .iter()
            .position(|s| *s == self)
            .and_then(|i| Self::ORDER.get(i + 1).copied())
    }
}

/// Rates at or above which a feature is demoted automatically. `None` means
/// not set yet, which blocks promotion to beta (thresholds come from pilot
/// data, never invented).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemotionThresholds {
    pub max_revert_rate: Option<f64>,
    pub max_regression_rate: Option<f64>,
}

/// `feature.yaml` (D3.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureManifest {
    pub id: String,
    pub name: String,
    pub tier: TierName,
    pub risk: Risk,
    #[serde(default)]
    pub matrix_refs: Vec<u32>,
    #[serde(default)]
    pub requires: Vec<String>,
    pub protected_title_policy: ProtectedTitlePolicy,
    pub extension_points: Vec<ExtensionPoint>,
    #[serde(default)]
    pub actuators: Vec<String>,
    pub metrics: Vec<String>,
    pub claims_allowed: Vec<Claim>,
    pub rollback_test: String,
    pub kill_switch: bool,
    pub lab_protocol: String,
    pub status: Stage,
    /// Written criteria to leave each stage (D3.5).
    pub exit_criteria: BTreeMap<Stage, String>,
    #[serde(default)]
    pub demotion: DemotionThresholds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestIssue {
    pub kind: IssueKind,
    pub field: &'static str,
    pub message: String,
}

/// Inputs the pure validator needs from its environment.
#[derive(Debug, Clone, Default)]
pub struct ValidationContext {
    /// Actuator ids registered in this build.
    pub known_actuators: BTreeSet<String>,
    /// Repository-relative paths that exist (for `lab_protocol`).
    pub existing_paths: BTreeSet<String>,
}

fn is_feature_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

const MEASURED: &[Claim] = &[
    Claim::RenderedFpsMeasured,
    Claim::LowsMeasured,
    Claim::FrameTimeConsistencyMeasured,
    Claim::LatencyProxyMeasured,
    Claim::StutterCountMeasured,
    Claim::LoadTimeMeasured,
    Claim::PingJitterMeasured,
];

impl FeatureManifest {
    pub fn from_yaml(text: &str) -> Result<Self, String> {
        serde_yaml_ng::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_yaml(&self) -> Result<String, String> {
        serde_yaml_ng::to_string(self).map_err(|e| e.to_string())
    }

    pub fn capabilities(&self) -> Vec<Capability> {
        self.requires
            .iter()
            .filter_map(|n| Capability::from_manifest_name(n))
            .collect()
    }

    /// All issues; the manifest is valid iff none has kind `Error`.
    pub fn validate(&self, ctx: &ValidationContext) -> Vec<ManifestIssue> {
        let mut out = Vec::new();
        let mut err = |field: &'static str, message: String| {
            out.push(ManifestIssue {
                kind: IssueKind::Error,
                field,
                message,
            });
        };
        if !is_feature_id(&self.id) {
            err(
                "id",
                format!(
                    "{:?} must be lowercase kebab-case, at most 64 chars",
                    self.id
                ),
            );
        }
        if self.name.trim().is_empty() {
            err("name", "must not be empty".into());
        }
        if self.tier == TierName::Hook || self.risk == Risk::R3 {
            err(
                "tier",
                "the Hook tier / R3 does not ship in v1 (C4.6)".into(),
            );
        }
        for r in &self.matrix_refs {
            if !(1..=50).contains(r) {
                err("matrix_refs", format!("{r} is outside 1..=50"));
            }
        }
        for n in &self.requires {
            if Capability::from_manifest_name(n).is_none() {
                err("requires", format!("unknown capability {n:?}"));
            }
        }
        let has_actuator_point = self.extension_points.contains(&ExtensionPoint::Actuator);
        if self.risk == Risk::R0 {
            if !self.actuators.is_empty() || has_actuator_point {
                err(
                    "actuators",
                    "R0 features are read-only and cannot declare actuators".into(),
                );
            }
            if self.claims_allowed != [Claim::DiagnosticOnly] {
                err(
                    "claims_allowed",
                    "R0 features may only claim diagnostic_only".into(),
                );
            }
        } else {
            if self.actuators.is_empty() || !has_actuator_point {
                err("actuators", "R1+ features change state, so they must list actuators and the actuator extension point".into());
            }
            let rt = self.rollback_test.trim().to_lowercase();
            if rt.is_empty() || rt.starts_with("n/a") {
                err(
                    "rollback_test",
                    "R1+ features need a rollback test description".into(),
                );
            }
            if !ctx.existing_paths.contains(&self.lab_protocol) {
                err(
                    "lab_protocol",
                    format!("{} does not exist", self.lab_protocol),
                );
            }
        }
        for a in &self.actuators {
            if !ctx.known_actuators.contains(a) {
                err("actuators", format!("actuator {a:?} is not registered"));
            }
        }
        if self.extension_points.is_empty() {
            err("extension_points", "must not be empty".into());
        }
        if self.claims_allowed.is_empty() {
            err("claims_allowed", "must not be empty".into());
        }
        if self.metrics.is_empty() {
            err("metrics", "must not be empty".into());
        }
        if !self.kill_switch {
            err(
                "kill_switch",
                "every feature must be remotely killable (D1.6)".into(),
            );
        }
        if !(self.lab_protocol.starts_with("docs/lab/") && self.lab_protocol.ends_with(".md")) {
            err("lab_protocol", "must be a docs/lab/*.md path".into());
        }
        if self.tier == TierName::Overlay
            && self.protected_title_policy == ProtectedTitlePolicy::Allowed
        {
            err(
                "protected_title_policy",
                "Overlay features are default-off in protected titles: use opt_in or blocked"
                    .into(),
            );
        }
        if self.tier == TierName::Lab
            && self.status >= Stage::Beta
            && !self.claims_allowed.iter().any(|c| MEASURED.contains(c))
        {
            err(
                "status",
                "Lab-tier features ship only with an A/B-proven measured claim".into(),
            );
        }
        for stage in Stage::ORDER
            .iter()
            .filter(|s| **s >= self.status && **s != Stage::Ga)
        {
            match self.exit_criteria.get(stage) {
                Some(c) if !c.trim().is_empty() => {}
                _ => err(
                    "exit_criteria",
                    format!("missing exit criteria for stage {stage:?}"),
                ),
            }
        }
        if self.status >= Stage::Beta
            && (self.demotion.max_revert_rate.is_none()
                || self.demotion.max_regression_rate.is_none())
        {
            err(
                "demotion",
                "beta/ga require demotion thresholds set from pilot data".into(),
            );
        }
        for (field, v) in [
            ("demotion", self.demotion.max_revert_rate),
            ("demotion", self.demotion.max_regression_rate),
        ] {
            if let Some(v) = v {
                if !(v.is_finite() && (0.0..=1.0).contains(&v)) {
                    err(field, format!("rate {v} must be within [0, 1]"));
                }
            }
        }
        if self.matrix_refs.is_empty() && self.risk >= Risk::R1 {
            out.push(ManifestIssue {
                kind: IssueKind::Warning,
                field: "matrix_refs",
                message: "no matrix reference; prioritization (D3.8) will treat it as housekeeping"
                    .into(),
            });
        }
        out
    }

    pub fn is_valid(&self, ctx: &ValidationContext) -> bool {
        self.validate(ctx)
            .iter()
            .all(|i| i.kind != IssueKind::Error)
    }
}
