use crate::version::{DottedVersion, VersionError, VersionRange};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

pub const PACK_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PackError {
    #[error("pack JSON does not match the schema: {0}")]
    Schema(String),
    #[error("unsupported pack schema version {found}; this build reads {supported}")]
    SchemaVersion { found: u32, supported: u32 },
    #[error("invalid identifier {0:?}")]
    BadIdentifier(String),
    #[error("duplicate entry key {0:?} with overlapping applicability")]
    DuplicateKey(String),
    #[error("entry {key:?}: {source}")]
    BadRange { key: String, source: VersionError },
    #[error("entry {0:?}: provenance must name who recorded it")]
    MissingProvenance(String),
}

/// Who or what established a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProvenanceSource {
    /// Owner supplied it (e.g. a file from a real install).
    OwnerSupplied { artifact: String },
    /// Measured on lab hardware; `receipt_id` points to the A/B Proof receipt.
    LabMeasured { receipt_id: String },
    /// Taken from official vendor documentation.
    VendorDocumentation { reference: String },
    /// Derived from other entries or artifacts.
    Derived { from: String },
    /// A builder assumption awaiting verification. Never `verified`.
    Assumption { rationale: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub source: ProvenanceSource,
    pub recorded_by: String,
    /// ISO-8601 date string, informational.
    pub recorded_on: String,
}

/// A build-dependent value. `unset` carries no value at all, so it can never
/// be mistaken for 0, null or "".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum BuildValue {
    Verified { value: serde_json::Value },
    Unverified { value: serde_json::Value },
    Unset { missing: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Applicability {
    /// Game title key, or `None` for entries that are not game-specific.
    pub title: Option<String>,
    pub game_build: Option<VersionRange>,
    pub driver: Option<VersionRange>,
    pub os_build: Option<VersionRange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileEntry {
    pub key: String,
    pub value: BuildValue,
    pub provenance: Provenance,
    pub applies_to: Applicability,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfilePack {
    pub schema_version: u32,
    pub pack_id: String,
    /// Strictly increasing per `pack_id`; checked by [`crate::PackStore`].
    pub pack_version: u64,
    pub description: String,
    pub entries: Vec<ProfileEntry>,
}

/// The versions of the running environment, each possibly unknown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildContext {
    pub title: Option<String>,
    pub game_build: Option<DottedVersion>,
    pub driver: Option<DottedVersion>,
    pub os_build: Option<DottedVersion>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lookup<'a> {
    Verified(&'a serde_json::Value, &'a Provenance),
    /// Present but not verified: callers must keep the dependent feature gated.
    Unverified(&'a serde_json::Value, &'a Provenance),
    /// Declared as not yet known; the feature stays disabled.
    Unset {
        missing: &'a str,
    },
    /// No entry applies to this context (includes an unknown required version).
    NotApplicable,
}

fn valid_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/'))
}

fn range_applies(range: &Option<VersionRange>, actual: &Option<DottedVersion>) -> bool {
    match (range, actual) {
        (None, _) => true,
        // A range is declared but the environment's version is unknown: fail closed.
        (Some(_), None) => false,
        (Some(r), Some(v)) => r.contains(v),
    }
}

impl Applicability {
    fn validate(&self, key: &str) -> Result<(), PackError> {
        for r in [&self.game_build, &self.driver, &self.os_build]
            .into_iter()
            .flatten()
        {
            r.validate().map_err(|source| PackError::BadRange {
                key: key.to_owned(),
                source,
            })?;
        }
        if let Some(t) = &self.title {
            if !valid_ident(t) {
                return Err(PackError::BadIdentifier(t.clone()));
            }
        }
        Ok(())
    }

    pub fn applies(&self, ctx: &BuildContext) -> bool {
        let title_ok = match &self.title {
            None => true,
            Some(t) => ctx.title.as_deref() == Some(t.as_str()),
        };
        title_ok
            && range_applies(&self.game_build, &ctx.game_build)
            && range_applies(&self.driver, &ctx.driver)
            && range_applies(&self.os_build, &ctx.os_build)
    }
}

impl ProfilePack {
    pub fn parse(payload: &[u8]) -> Result<Self, PackError> {
        let pack: Self =
            serde_json::from_slice(payload).map_err(|e| PackError::Schema(e.to_string()))?;
        pack.validate()?;
        Ok(pack)
    }

    pub fn validate(&self) -> Result<(), PackError> {
        if self.schema_version != PACK_SCHEMA_VERSION {
            return Err(PackError::SchemaVersion {
                found: self.schema_version,
                supported: PACK_SCHEMA_VERSION,
            });
        }
        if !valid_ident(&self.pack_id) {
            return Err(PackError::BadIdentifier(self.pack_id.clone()));
        }
        let mut seen = BTreeSet::new();
        for e in &self.entries {
            if !valid_ident(&e.key) {
                return Err(PackError::BadIdentifier(e.key.clone()));
            }
            if e.provenance.recorded_by.trim().is_empty() {
                return Err(PackError::MissingProvenance(e.key.clone()));
            }
            if matches!(e.provenance.source, ProvenanceSource::Assumption { .. })
                && matches!(e.value, BuildValue::Verified { .. })
            {
                return Err(PackError::Schema(format!(
                    "entry {:?}: an assumption cannot be marked verified",
                    e.key
                )));
            }
            e.applies_to.validate(&e.key)?;
            // Conservative: one entry per (key, applicability). Overlap between
            // different ranges is resolved at lookup by refusing ambiguity.
            if !seen.insert((e.key.clone(), format!("{:?}", e.applies_to))) {
                return Err(PackError::DuplicateKey(e.key.clone()));
            }
        }
        Ok(())
    }

    /// Looks up `key` for `ctx`. If more than one entry applies, the result is
    /// treated as `NotApplicable` (ambiguous data must not be guessed between).
    pub fn lookup<'a>(&'a self, key: &str, ctx: &BuildContext) -> Lookup<'a> {
        let mut hits = self
            .entries
            .iter()
            .filter(|e| e.key == key && e.applies_to.applies(ctx));
        let (Some(e), None) = (hits.next(), hits.next()) else {
            return Lookup::NotApplicable;
        };
        match &e.value {
            BuildValue::Verified { value } => Lookup::Verified(value, &e.provenance),
            BuildValue::Unverified { value } => Lookup::Unverified(value, &e.provenance),
            BuildValue::Unset { missing } => Lookup::Unset { missing },
        }
    }
}
