//! Per-feature remote kill switch (D1.6).
//!
//! A manifest is signed data (domain `torque-killswitch-v1`), never code. It
//! can only make the product *do less*: pause a feature, or pause it and
//! revert what it changed. It cannot enable anything that is otherwise gated,
//! so a stolen signing key can at worst switch features off.
//!
//! Rules: verify, then parse, then require a strictly newer
//! `manifest_version` than the last accepted one. A rejected manifest leaves
//! the last good state in place. With no manifest ever accepted, nothing is
//! killed (the product must work offline after activation, A9.1).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;
use torque_signing::{verify_detached, SignatureEnvelope, TrustedKeys};

pub const KILLSWITCH_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillState {
    /// No restriction from the kill switch (other gates still apply).
    Enabled,
    /// Do not start new work for this feature; existing changes stay.
    Paused,
    /// Pause and revert every active change the feature made.
    PausedAndReverted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureKill {
    pub state: KillState,
    /// Localization key shown to the user (E6 `killswitch.notice`).
    pub message_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KillSwitchManifest {
    pub schema_version: u32,
    pub manifest_version: u64,
    /// ISO-8601, informational.
    pub issued_on: String,
    pub features: BTreeMap<String, FeatureKill>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KillSwitchError {
    #[error(transparent)]
    Signature(#[from] torque_signing::SignatureError),
    #[error("manifest JSON is invalid: {0}")]
    Schema(String),
    #[error("unsupported schema version {0}")]
    SchemaVersion(u32),
    #[error("manifest version {offered} is not newer than accepted {accepted}")]
    NotNewer { offered: u64, accepted: u64 },
    #[error("invalid feature id {0:?}")]
    BadFeatureId(String),
}

fn valid_feature_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl KillSwitchManifest {
    pub fn parse(payload: &[u8]) -> Result<Self, KillSwitchError> {
        let m: Self =
            serde_json::from_slice(payload).map_err(|e| KillSwitchError::Schema(e.to_string()))?;
        if m.schema_version != KILLSWITCH_SCHEMA_VERSION {
            return Err(KillSwitchError::SchemaVersion(m.schema_version));
        }
        if let Some(bad) = m.features.keys().find(|k| !valid_feature_id(k)) {
            return Err(KillSwitchError::BadFeatureId(bad.clone()));
        }
        Ok(m)
    }
}

/// The client's kill-switch state. Persisting it is the service's job.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillSwitch {
    accepted: Option<KillSwitchManifest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub feature_id: String,
    pub from: KillState,
    pub to: KillState,
    pub message_key: String,
}

impl KillSwitch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self, feature_id: &str) -> KillState {
        self.accepted
            .as_ref()
            .and_then(|m| m.features.get(feature_id))
            .map_or(KillState::Enabled, |f| f.state)
    }

    pub fn accepted_version(&self) -> Option<u64> {
        self.accepted.as_ref().map(|m| m.manifest_version)
    }

    /// Verifies and applies a manifest. Returns the per-feature transitions so
    /// the service can pause features, revert (for `PausedAndReverted`) and
    /// emit `killswitch_notice` events.
    pub fn apply_signed(
        &mut self,
        payload: &[u8],
        envelope: &SignatureEnvelope,
        keys: &TrustedKeys,
    ) -> Result<Vec<Transition>, KillSwitchError> {
        verify_detached(torque_signing::domain::KILL_SWITCH, payload, envelope, keys)?;
        let next = KillSwitchManifest::parse(payload)?;
        if let Some(accepted) = self.accepted_version() {
            if next.manifest_version <= accepted {
                return Err(KillSwitchError::NotNewer {
                    offered: next.manifest_version,
                    accepted,
                });
            }
        }
        let mut ids: Vec<&String> = next.features.keys().collect();
        if let Some(prev) = &self.accepted {
            ids.extend(prev.features.keys());
        }
        ids.sort();
        ids.dedup();
        let transitions = ids
            .into_iter()
            .filter_map(|id| {
                let from = self.state(id);
                let (to, message_key) = next
                    .features
                    .get(id)
                    .map_or((KillState::Enabled, String::new()), |f| {
                        (f.state, f.message_key.clone())
                    });
                (from != to).then(|| Transition {
                    feature_id: id.clone(),
                    from,
                    to,
                    message_key,
                })
            })
            .collect();
        self.accepted = Some(next);
        Ok(transitions)
    }
}
