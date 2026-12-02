//! Extension points (D3.2). New code is needed only for new Probes and
//! Actuators (the Actuator trait lives in `torque-actuator`); analysis and
//! advice can be data (rule packs) or code implementing these traits.

use std::collections::BTreeMap;
use thiserror::Error;
use torque_capability::Capability;
use torque_rules::{FactValue, Facts};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProbeError {
    #[error("required capability unavailable: {0}")]
    Unavailable(String),
    #[error("platform query failed: {0}")]
    Platform(String),
}

/// Reads facts. Must not change state and must be cheap enough to run while
/// a game is running only if `safe_while_gaming` is true (D1.5).
pub trait Probe {
    fn id(&self) -> &'static str;
    fn required_capabilities(&self) -> Vec<Capability>;
    fn safe_while_gaming(&self) -> bool;
    /// Fact paths this probe can produce (for rule-pack validation).
    fn provides(&self) -> Vec<String>;
    /// Every path in `provides()` must appear in the output; unreadable ones
    /// as `FactValue::Unknown`, never as a default value.
    fn collect(&mut self) -> Result<Vec<(String, FactValue)>, ProbeError>;
}

/// Turns facts into findings. Pure.
pub trait Analyzer {
    fn id(&self) -> &'static str;
    fn analyze(&self, facts: &Facts) -> Vec<torque_api::Finding>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advice {
    pub finding_id: String,
    pub advice_key: String,
    /// Existing actuator that could address the finding, if any.
    pub actuator_id: Option<String>,
}

/// Turns findings into user guidance. Pure.
pub trait Advisor {
    fn id(&self) -> &'static str;
    fn advise(&self, finding: &torque_api::Finding) -> Option<Advice>;
}

/// Where a game's settings live, as detected on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsLocation {
    pub path: String,
}

pub type SettingsKey = String;

/// A parsed settings document: the original bytes (for byte-exact backup and
/// restore) plus the values the adapter understands.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsDocument {
    pub original_bytes: Vec<u8>,
    pub values: BTreeMap<SettingsKey, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsChange {
    pub key: SettingsKey,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    #[error("settings file not found")]
    NotFound,
    #[error("key {0:?} is not in this adapter's verified schema")]
    UnknownKey(String),
    #[error("value {value:?} is invalid for {key:?}")]
    BadValue { key: String, value: String },
    #[error("file could not be parsed: {0}")]
    Parse(String),
    #[error("I/O: {0}")]
    Io(String),
}

/// Per-game/engine settings access (A5). Paths and keys come from profile
/// packs and stay `unset` until verified; an adapter with unset data must
/// return `NotFound`/`UnknownKey`, never guess. Writes happen only through a
/// journaled actuator that calls `backup` first and `restore` on revert.
pub trait SettingsAdapter {
    fn id(&self) -> &'static str;
    fn detect(&self) -> Result<Option<SettingsLocation>, SettingsError>;
    fn read(&self, at: &SettingsLocation) -> Result<SettingsDocument, SettingsError>;
    /// Pure: returns the patched bytes, changing nothing on disk.
    fn patch(
        &self,
        doc: &SettingsDocument,
        changes: &[SettingsChange],
    ) -> Result<Vec<u8>, SettingsError>;
    /// Keys this adapter is allowed to change (from a verified profile pack).
    fn schema(&self) -> Vec<SettingsKey>;
    fn backup(&self, at: &SettingsLocation) -> Result<Vec<u8>, SettingsError>;
    /// Checks that `next` differs from `current` only in schema keys with
    /// allowed values (used by the journaled settings-file actuator).
    fn validate_transition(&self, current: &[u8], next: &[u8]) -> Result<(), SettingsError>;
    fn restore(&self, at: &SettingsLocation, original: &[u8]) -> Result<(), SettingsError>;
}
