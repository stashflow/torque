//! Feature Factory (master prompt D3).
//!
//! A feature is a validated manifest plus modules plugged into extension
//! points. Whether a feature may run is a pure decision over its manifest,
//! the capability gate, the kill switch and the runtime mode.

mod ext;
mod gate;
mod manifest;
mod rules_bridge;

pub use ext::{
    Advice, Advisor, Analyzer, Probe, ProbeError, SettingsAdapter, SettingsChange,
    SettingsDocument, SettingsError, SettingsKey, SettingsLocation,
};
pub use gate::{decide, promote, should_demote, FeatureDecision, ObservedRates, RuntimeMode};
pub use manifest::{
    DemotionThresholds, ExtensionPoint, FeatureManifest, IssueKind, ManifestIssue,
    ProtectedTitlePolicy, Risk, Stage, TierName, ValidationContext,
};
pub use rules_bridge::{RulePackAnalyzer, RuleProposal};
