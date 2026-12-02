//! Journaled quarantine (D2.1 rule 1). Moving is a rename inside the same
//! volume (a cross-volume rename fails and the item is skipped; Torque never
//! copies-then-deletes), so restore is byte-identical by construction.
//! Store layout: `<store>/<item>/payload` and `<store>/<item>/meta.json`,
//! where `<item>` = first 32 hex chars of SHA-256(original path).

use crate::paths::{excluded, SafeRoot};
use crate::scan::InUse;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use torque_actuator::{
    ActuationContext, Actuator, ActuatorError, RiskClass, StateSnapshot, Target, Tier,
};
use torque_policy::{ActionClass, ActionDescriptor};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMeta {
    pub original_path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarantineStore {
    pub dir: PathBuf,
}

impl QuarantineStore {
    pub fn item_id(original: &Path) -> String {
        hex::encode(&Sha256::digest(original.to_string_lossy().as_bytes())[..16])
    }

    pub fn payload(&self, item: &str) -> PathBuf {
        self.dir.join(item).join("payload")
    }

    pub fn meta(&self, item: &str) -> PathBuf {
        self.dir.join(item).join("meta.json")
    }

    /// Items currently held, with metadata.
    pub fn items(&self) -> Vec<(String, ItemMeta)> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut v: Vec<(String, ItemMeta)> = rd
            .flatten()
            .filter_map(|e| {
                let id = e.file_name().to_string_lossy().into_owned();
                let m = std::fs::read(self.meta(&id)).ok()?;
                Some((id, serde_json::from_slice(&m).ok()?))
            })
            .filter(|(id, _)| self.payload(id).is_file())
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
}

fn sha_file(p: &Path) -> Result<String, ActuatorError> {
    let b = std::fs::read(p).map_err(|e| ActuatorError::Platform(e.to_string()))?;
    Ok(hex::encode(Sha256::digest(&b)))
}

/// Actuator `clean.quarantine`. Target = original file path. State:
/// `{"at":"original","sha256":…}` | `{"at":"quarantine","item":…,"sha256":…}`
/// | `{"at":"gone"}`.
pub struct QuarantineActuator {
    pub store: QuarantineStore,
    /// Roots items may come from: allowlisted junk roots, or a folder the
    /// user explicitly chose for Twin Finder.
    pub roots: Vec<SafeRoot>,
    pub in_use: Arc<dyn InUse + Send + Sync>,
}

impl std::fmt::Debug for QuarantineActuator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuarantineActuator")
            .field("store", &self.store)
            .finish()
    }
}

impl QuarantineActuator {
    pub const ID: &'static str = "clean.quarantine";

    /// The intended state for quarantining `original` whose bytes hash to `sha256`.
    pub fn quarantined(original: &Path, sha256: &str) -> StateSnapshot {
        StateSnapshot(
            json!({"at": "quarantine", "item": QuarantineStore::item_id(original), "sha256": sha256}),
        )
    }

    fn at(s: &StateSnapshot) -> Result<&str, ActuatorError> {
        s.0.get("at")
            .and_then(Value::as_str)
            .ok_or_else(|| ActuatorError::BadState("missing at".into()))
    }

    fn move_file(from: &Path, to: &Path) -> Result<(), ActuatorError> {
        if to.exists() {
            return Err(ActuatorError::Platform(format!(
                "{} already exists",
                to.display()
            )));
        }
        std::fs::rename(from, to).map_err(|e| {
            ActuatorError::Platform(format!("rename failed (cross-volume or in use?): {e}"))
        })
    }
}

impl Actuator for QuarantineActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }
    fn required_capabilities(&self) -> Vec<torque_capability::Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        Ok(ActionDescriptor {
            class: ActionClass::QuarantineMove { path: t.0.clone() },
            reversible: true,
        })
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let p = Path::new(&t.0);
        if Self::at(intended).map_err(|e| e.to_string())? != "quarantine" {
            return Err("only moving into quarantine is requested; restore is revert".into());
        }
        // Already quarantined exactly as intended: idempotent no-op.
        if self.snapshot(t).ok().as_ref() == Some(intended) {
            return Ok(());
        }
        if let Some(x) = excluded(p) {
            return Err(format!("excluded location ({x})"));
        }
        let inside = self.roots.iter().any(|r| r.contains(p).is_ok());
        if !inside {
            return Err("not inside an allowlisted or user-chosen root (or a link)".into());
        }
        if !std::fs::symlink_metadata(p)
            .map(|m| m.is_file())
            .unwrap_or(false)
        {
            return Err("not a regular file".into());
        }
        if self.in_use.in_use(p) {
            return Err("file is in use; never closing other processes to clean".into());
        }
        let want = intended
            .0
            .get("sha256")
            .and_then(Value::as_str)
            .unwrap_or("");
        if sha_file(p).map_err(|e| e.to_string())? != want {
            return Err("file changed since the scan".into());
        }
        Ok(())
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        let p = Path::new(&t.0);
        let item = QuarantineStore::item_id(p);
        if p.is_file() {
            Ok(StateSnapshot(
                json!({"at": "original", "sha256": sha_file(p)?}),
            ))
        } else if self.store.payload(&item).is_file() {
            Ok(StateSnapshot(
                json!({"at": "quarantine", "item": item, "sha256": sha_file(&self.store.payload(&item))?}),
            ))
        } else {
            Ok(StateSnapshot(json!({"at": "gone"})))
        }
    }
    fn apply(&mut self, t: &Target, _: &StateSnapshot) -> Result<(), ActuatorError> {
        let p = Path::new(&t.0);
        let item = QuarantineStore::item_id(p);
        let dir = self.store.dir.join(&item);
        std::fs::create_dir_all(&dir).map_err(|e| ActuatorError::Platform(e.to_string()))?;
        let size = std::fs::metadata(p)
            .map(|m| m.len())
            .map_err(|e| ActuatorError::Platform(e.to_string()))?;
        let meta = serde_json::to_vec(&ItemMeta {
            original_path: t.0.clone(),
            size,
        })
        .map_err(|e| ActuatorError::Platform(e.to_string()))?;
        std::fs::write(self.store.meta(&item), meta)
            .map_err(|e| ActuatorError::Platform(e.to_string()))?;
        Self::move_file(p, &self.store.payload(&item))
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        let p = Path::new(&t.0);
        let item = QuarantineStore::item_id(p);
        match Self::at(prior)? {
            "original" if p.is_file() => Ok(()),
            "original" => {
                let payload = self.store.payload(&item);
                if !payload.is_file() {
                    return Err(ActuatorError::Platform(
                        "quarantined copy is missing (purged?)".into(),
                    ));
                }
                Self::move_file(&payload, p)?;
                let _ = std::fs::remove_file(self.store.meta(&item));
                let _ = std::fs::remove_dir(self.store.dir.join(&item));
                Ok(())
            }
            other => Err(ActuatorError::BadState(format!(
                "cannot restore to {other}"
            ))),
        }
    }
}
