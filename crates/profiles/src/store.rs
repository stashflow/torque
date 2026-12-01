use crate::signing::VerifiedPack;
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StoreError {
    #[error("pack {pack_id} version {offered} is not newer than installed {installed} (rollback refused)")]
    NotNewer {
        pack_id: String,
        offered: u64,
        installed: u64,
    },
    #[error("pack {pack_id} version {version} was already installed with different content")]
    ConflictingContent { pack_id: String, version: u64 },
    #[error("pack {0} has no earlier version to roll back to")]
    NothingToRollBack(String),
    #[error("unknown pack {0}")]
    UnknownPack(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    Installed {
        version: u64,
    },
    /// Same version, same bytes: no-op.
    AlreadyInstalled {
        version: u64,
    },
}

#[derive(Debug, Clone, Default)]
struct PackHistory {
    /// Every accepted version in install order; versions strictly increase.
    accepted: Vec<VerifiedPack>,
    /// Index into `accepted` of the active pack.
    active: usize,
}

/// Installed packs. Remote installs must be strictly newer than anything ever
/// accepted (anti-rollback); the *user* may roll back locally to an earlier
/// accepted version, which never lowers the high-water mark.
#[derive(Debug, Clone, Default)]
pub struct PackStore {
    packs: BTreeMap<String, PackHistory>,
}

impl PackStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn install(&mut self, vp: VerifiedPack) -> Result<InstallOutcome, StoreError> {
        let id = vp.pack.pack_id.clone();
        let version = vp.pack.pack_version;
        let hist = self.packs.entry(id.clone()).or_default();
        if let Some(newest) = hist.accepted.last() {
            let installed = newest.pack.pack_version;
            if version == installed {
                return if newest.payload_sha256 == vp.payload_sha256 {
                    Ok(InstallOutcome::AlreadyInstalled { version })
                } else {
                    Err(StoreError::ConflictingContent {
                        pack_id: id,
                        version,
                    })
                };
            }
            if version < installed {
                return Err(StoreError::NotNewer {
                    pack_id: id,
                    offered: version,
                    installed,
                });
            }
        }
        hist.accepted.push(vp);
        hist.active = hist.accepted.len() - 1;
        Ok(InstallOutcome::Installed { version })
    }

    /// User-initiated local rollback to the previously accepted version.
    pub fn rollback(&mut self, pack_id: &str) -> Result<u64, StoreError> {
        let hist = self
            .packs
            .get_mut(pack_id)
            .ok_or_else(|| StoreError::UnknownPack(pack_id.to_owned()))?;
        if hist.active == 0 {
            return Err(StoreError::NothingToRollBack(pack_id.to_owned()));
        }
        hist.active -= 1;
        Ok(hist.accepted[hist.active].pack.pack_version)
    }

    pub fn active(&self, pack_id: &str) -> Option<&VerifiedPack> {
        self.packs.get(pack_id).map(|h| &h.accepted[h.active])
    }

    pub fn high_water_mark(&self, pack_id: &str) -> Option<u64> {
        self.packs
            .get(pack_id)
            .and_then(|h| h.accepted.last())
            .map(|p| p.pack.pack_version)
    }
}
