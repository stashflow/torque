use crate::expr::{evaluate, parse, EvalError, Expr, Facts, Limits, ParseError, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;
use torque_policy::claims::Claim;
use torque_signing::{verify_detached, SignatureEnvelope, TrustedKeys};

pub const RULE_PACK_SCHEMA_VERSION: u32 = 1;
const MAX_RULES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Advisory,
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindingTemplate {
    pub severity: Severity,
    pub why_key: String,
    /// Fact paths shown as evidence; must include every fact the condition reads.
    pub evidence: Vec<String>,
    pub claims_allowed: Vec<Claim>,
}

/// What a fired rule hands to the feature runtime. Neither variant changes
/// state by itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Advise {
        advice_key: String,
    },
    /// Proposes a change through an existing, registered actuator. The
    /// runtime routes it through `Engine::apply_change` (policy + journal).
    ProposeChange {
        actuator_id: String,
        target: String,
        intended: serde_json::Value,
        why_key: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub feature_id: String,
    pub condition: String,
    pub finding: FindingTemplate,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulePack {
    pub schema_version: u32,
    pub pack_id: String,
    pub pack_version: u64,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RulePackError {
    #[error(transparent)]
    Signature(#[from] torque_signing::SignatureError),
    #[error("rule pack JSON is invalid: {0}")]
    Schema(String),
    #[error("unsupported schema version {0}")]
    SchemaVersion(u32),
    #[error("too many rules (limit {0})")]
    TooManyRules(usize),
    #[error("invalid identifier {0:?}")]
    BadIdentifier(String),
    #[error("duplicate rule id {0:?}")]
    DuplicateRule(String),
    #[error("rule {rule}: condition does not parse: {error}")]
    Condition { rule: String, error: ParseError },
    #[error("rule {rule}: evidence is missing fact {fact:?} read by the condition")]
    EvidenceIncomplete { rule: String, fact: String },
    #[error("rule {rule}: claims_allowed is empty")]
    NoClaims { rule: String },
    #[error("rule {rule}: actuator {actuator:?} is not registered")]
    UnknownActuator { rule: String, actuator: String },
    #[error(
        "rule {rule}: a change proposal may only claim diagnostic_only; gains need A/B receipts"
    )]
    ChangeClaimsGain { rule: String },
}

fn ident_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_' | b'/')
        })
}

/// A validated pack with its conditions compiled.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPack {
    pub pack: RulePack,
    pub conditions: Vec<Expr>,
}

impl RulePack {
    /// Validates and compiles. `known_actuators` are the ids registered in this
    /// build; a rule naming anything else is refused at load.
    pub fn compile(
        self,
        known_actuators: &BTreeSet<String>,
        limits: &Limits,
    ) -> Result<CompiledPack, RulePackError> {
        if self.schema_version != RULE_PACK_SCHEMA_VERSION {
            return Err(RulePackError::SchemaVersion(self.schema_version));
        }
        if !ident_ok(&self.pack_id) {
            return Err(RulePackError::BadIdentifier(self.pack_id.clone()));
        }
        if self.rules.len() > MAX_RULES {
            return Err(RulePackError::TooManyRules(MAX_RULES));
        }
        let mut ids = BTreeSet::new();
        let mut conditions = Vec::with_capacity(self.rules.len());
        for r in &self.rules {
            for id in [&r.id, &r.feature_id, &r.finding.why_key] {
                if !ident_ok(id) {
                    return Err(RulePackError::BadIdentifier(id.clone()));
                }
            }
            if !ids.insert(r.id.clone()) {
                return Err(RulePackError::DuplicateRule(r.id.clone()));
            }
            let expr = parse(&r.condition, limits).map_err(|error| RulePackError::Condition {
                rule: r.id.clone(),
                error,
            })?;
            let evidence: BTreeSet<&String> = r.finding.evidence.iter().collect();
            if let Some(fact) = expr.facts().into_iter().find(|f| !evidence.contains(f)) {
                return Err(RulePackError::EvidenceIncomplete {
                    rule: r.id.clone(),
                    fact,
                });
            }
            if r.finding.claims_allowed.is_empty() {
                return Err(RulePackError::NoClaims { rule: r.id.clone() });
            }
            if let Action::ProposeChange {
                actuator_id,
                why_key,
                ..
            } = &r.action
            {
                if !known_actuators.contains(actuator_id) {
                    return Err(RulePackError::UnknownActuator {
                        rule: r.id.clone(),
                        actuator: actuator_id.clone(),
                    });
                }
                if !ident_ok(why_key) {
                    return Err(RulePackError::BadIdentifier(why_key.clone()));
                }
                if r.finding.claims_allowed != [Claim::DiagnosticOnly] {
                    return Err(RulePackError::ChangeClaimsGain { rule: r.id.clone() });
                }
            }
            conditions.push(expr);
        }
        Ok(CompiledPack {
            pack: self,
            conditions,
        })
    }
}

/// Verify, then parse, then validate and compile.
pub fn load_signed(
    payload: &[u8],
    envelope: &SignatureEnvelope,
    keys: &TrustedKeys,
    known_actuators: &BTreeSet<String>,
    limits: &Limits,
) -> Result<CompiledPack, RulePackError> {
    verify_detached(torque_signing::domain::RULE_PACK, payload, envelope, keys)?;
    let pack: RulePack =
        serde_json::from_slice(payload).map_err(|e| RulePackError::Schema(e.to_string()))?;
    pack.compile(known_actuators, limits)
}

#[derive(Debug, Clone, PartialEq)]
pub enum RuleOutcome {
    Fired {
        rule_id: String,
    },
    NotFired {
        rule_id: String,
    },
    /// The condition evaluated to Unknown; lists facts that were unknown.
    Undetermined {
        rule_id: String,
        unknown_facts: Vec<String>,
    },
    /// Evaluation error (type mismatch, fuel, arithmetic). Surfaced, never hidden.
    Error {
        rule_id: String,
        error: EvalError,
    },
}

/// Pure: evaluates every rule against `facts`, in pack order.
pub fn evaluate_pack(compiled: &CompiledPack, facts: &Facts, limits: &Limits) -> Vec<RuleOutcome> {
    compiled
        .pack
        .rules
        .iter()
        .zip(&compiled.conditions)
        .map(|(rule, cond)| {
            let rule_id = rule.id.clone();
            match evaluate(cond, facts, limits) {
                Ok(Value::Bool(true)) => RuleOutcome::Fired { rule_id },
                Ok(Value::Bool(false)) => RuleOutcome::NotFired { rule_id },
                Ok(Value::Unknown) => RuleOutcome::Undetermined {
                    rule_id,
                    unknown_facts: cond
                        .facts()
                        .into_iter()
                        .filter(|f| {
                            !matches!(
                                facts.get(f),
                                Some(crate::FactValue::Bool(_) | crate::FactValue::Text(_))
                            ) && !matches!(facts.get(f), Some(crate::FactValue::Number(v)) if v.is_finite())
                        })
                        .collect(),
                },
                Ok(other) => RuleOutcome::Error {
                    rule_id,
                    error: EvalError::Type(format!("condition produced {other:?}, not a bool")),
                },
                Err(error) => RuleOutcome::Error { rule_id, error },
            }
        })
        .collect()
}
