use crate::ext::Analyzer;
use crate::manifest::{FeatureManifest, TierName};
use torque_api::{Finding, Provenance, Severity as ApiSeverity};
use torque_rules::{evaluate_pack, Action, CompiledPack, Facts, Limits, RuleOutcome, Severity};

/// A change a fired rule proposes. The runtime must route it through
/// `Engine::apply_change`; nothing here can apply it.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleProposal {
    pub rule_id: String,
    pub actuator_id: String,
    pub target: String,
    pub intended: serde_json::Value,
    pub why_key: String,
}

/// Runs a compiled rule pack as an [`Analyzer`] for one feature.
#[derive(Debug, Clone)]
pub struct RulePackAnalyzer {
    pub compiled: CompiledPack,
    pub feature: FeatureManifest,
    pub limits: Limits,
    pub provenance: Provenance,
}

fn api_severity(s: Severity) -> ApiSeverity {
    match s {
        Severity::Info => ApiSeverity::Info,
        Severity::Advisory => ApiSeverity::Advisory,
        Severity::Warning => ApiSeverity::Warning,
        Severity::Critical => ApiSeverity::Critical,
    }
}

fn tier_name(t: TierName) -> &'static str {
    match t {
        TierName::Safe => "safe",
        TierName::Overlay => "overlay",
        TierName::Hook => "hook",
        TierName::Lab => "lab",
    }
}

impl RulePackAnalyzer {
    /// Findings and proposals for the rules of this feature that fired.
    /// Claims on a finding are the intersection of the rule's and the
    /// feature's `claims_allowed`, so a rule pack can never widen a claim.
    pub fn run(&self, facts: &Facts) -> (Vec<Finding>, Vec<RuleProposal>, Vec<RuleOutcome>) {
        let outcomes = evaluate_pack(&self.compiled, facts, &self.limits);
        let mut findings = Vec::new();
        let mut proposals = Vec::new();
        for (rule, outcome) in self.compiled.pack.rules.iter().zip(&outcomes) {
            if rule.feature_id != self.feature.id || !matches!(outcome, RuleOutcome::Fired { .. }) {
                continue;
            }
            let claims: Vec<String> = rule
                .finding
                .claims_allowed
                .iter()
                .filter(|c| self.feature.claims_allowed.contains(c))
                .map(ToString::to_string)
                .collect();
            let reversible = matches!(rule.action, Action::ProposeChange { .. });
            findings.push(Finding {
                id: rule.id.clone(),
                severity: api_severity(rule.finding.severity),
                why_key: rule.finding.why_key.clone(),
                why_args: serde_json::Map::new(),
                evidence_refs: rule
                    .finding
                    .evidence
                    .iter()
                    .map(|e| format!("fact:{e}"))
                    .collect(),
                tier: tier_name(self.feature.tier).to_owned(),
                risk_class: format!("{:?}", self.feature.risk),
                reversible,
                undo_token: None,
                claims_allowed: claims,
                confidence: None,
                provenance: self.provenance,
            });
            if let Action::ProposeChange {
                actuator_id,
                target,
                intended,
                why_key,
            } = &rule.action
            {
                if self.feature.actuators.contains(actuator_id) {
                    proposals.push(RuleProposal {
                        rule_id: rule.id.clone(),
                        actuator_id: actuator_id.clone(),
                        target: target.clone(),
                        intended: intended.clone(),
                        why_key: why_key.clone(),
                    });
                }
            }
        }
        (findings, proposals, outcomes)
    }
}

impl Analyzer for RulePackAnalyzer {
    fn id(&self) -> &'static str {
        "rule-pack"
    }

    fn analyze(&self, facts: &Facts) -> Vec<Finding> {
        self.run(facts).0
    }
}
