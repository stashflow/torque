//! Actuators and the transaction engine.
//!
//! Every system change goes through [`Engine::apply_change`], which enforces,
//! in order: an open session, Safe Mode, the tier gate (A4), capability
//! requirements, quarantine, actuator preconditions, then the A6 protocol:
//! snapshot → durable journal record → apply → journal → verify → journal,
//! reverting immediately (and quarantining) on a failed apply or verify.

mod engine;
mod tier;

pub use engine::{
    ApplyOutcome, Clock, Engine, EngineError, FixedClock, HookDecision, NoHooks, RevertOutcome,
    StartupReport, Step, StepHooks, SystemClock, UndoReport,
};
pub use tier::{tier_permitted, RiskClass, Tier, TierDenial, TitleContext, TitleProtection};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;
use torque_capability::{Capability, CapabilityMap};

/// An opaque, serializable state value. Equality is the verification rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateSnapshot(pub serde_json::Value);

/// Machine-readable target identifier, journaled with every transaction so a
/// revert after a crash can address the same target.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Target(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ActuatorError {
    #[error("target {0:?} is not addressable by this actuator")]
    BadTarget(String),
    #[error("state value is not valid for this target: {0}")]
    BadState(String),
    #[error("platform operation failed: {0}")]
    Platform(String),
}

/// Context for one change request.
#[derive(Debug, Clone)]
pub struct ActuationContext<'a> {
    pub capabilities: &'a CapabilityMap,
    /// Key for per-hardware quarantine scopes.
    pub hardware_key: String,
    /// The game this change is for, if any.
    pub title: Option<TitleContext>,
    /// LAB-tier features are off unless the user turned them on.
    pub lab_opt_in: bool,
}

/// One state-changing capability. Implementations must be able to revert from
/// `(target, prior)` alone, because after a crash that is all that survives.
pub trait Actuator {
    fn id(&self) -> &'static str;
    fn tier(&self) -> Tier;
    fn risk(&self) -> RiskClass;
    fn required_capabilities(&self) -> Vec<Capability>;
    /// Name of the verification rule, journaled for audit.
    fn verifier(&self) -> &'static str {
        "readback-equals-intended"
    }
    /// Describes the change for the Do-No-Harm policy engine. Called before
    /// anything is journaled; a refused description stops the change.
    fn describe(
        &self,
        target: &Target,
        intended: &StateSnapshot,
    ) -> Result<torque_policy::ActionDescriptor, ActuatorError>;
    /// Actuator-specific checks. Must not change state.
    fn preconditions(
        &self,
        target: &Target,
        intended: &StateSnapshot,
        ctx: &ActuationContext<'_>,
    ) -> Result<(), String>;
    fn snapshot(&self, target: &Target) -> Result<StateSnapshot, ActuatorError>;
    fn apply(&mut self, target: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError>;
    fn verify(&self, target: &Target, intended: &StateSnapshot) -> Result<bool, ActuatorError> {
        Ok(&self.snapshot(target)? == intended)
    }
    fn revert(&mut self, target: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError>;
}

/// A request to move `target` to `intended` via actuator `actuator_id`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeRequest {
    pub actuator_id: String,
    pub target: Target,
    pub intended: StateSnapshot,
    /// Localization key explaining why this change is made (Change Ledger, D1.2).
    pub why_key: String,
}

/// Actuators by id. Recovery resolves journaled `actuator_id`s through this.
#[derive(Default)]
pub struct ActuatorRegistry {
    actuators: BTreeMap<&'static str, Box<dyn Actuator>>,
}

impl std::fmt::Debug for ActuatorRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActuatorRegistry")
            .field("ids", &self.actuators.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ActuatorRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an actuator; a duplicate id is a programming error and is refused.
    pub fn register(&mut self, actuator: Box<dyn Actuator>) -> Result<(), String> {
        let id = actuator.id();
        if self.actuators.contains_key(id) {
            return Err(format!("duplicate actuator id {id}"));
        }
        self.actuators.insert(id, actuator);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&dyn Actuator> {
        self.actuators.get(id).map(|b| b.as_ref())
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut (dyn Actuator + 'static)> {
        self.actuators.get_mut(id).map(|b| b.as_mut())
    }
}
