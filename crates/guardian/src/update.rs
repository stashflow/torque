use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Component, Path};
use thiserror::Error;
use torque_signing::{verify_detached, SignatureEnvelope, TrustedKeys};

pub const UPDATE_DOMAIN: &[u8] = torque_signing::domain::UPDATE_MANIFEST;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateFile {
    /// Relative path inside the install directory.
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateManifest {
    pub format: String,
    /// Strictly increasing across manifests.
    pub manifest_version: u64,
    /// Product version string, informational.
    pub product_version: String,
    pub files: Vec<UpdateFile>,
    /// 0..=100: share of devices offered this update (staged rollout).
    pub rollout_percent: u8,
    /// Kill switch for the rollout itself.
    pub paused: bool,
    /// When set, devices on a newer manifest are told to roll back to this one.
    pub rollback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateError {
    #[error(transparent)]
    Signature(#[from] torque_signing::SignatureError),
    #[error("manifest invalid: {0}")]
    Invalid(String),
    #[error("manifest version {offered} is not newer than installed {installed}")]
    NotNewer { offered: u64, installed: u64 },
    #[error("file {path}: {problem}")]
    File { path: String, problem: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdatePlan {
    Install(UpdateManifest),
    /// A signed rollback to an earlier manifest.
    RollBack(UpdateManifest),
    Skip(&'static str),
}

fn safe_relative(p: &str) -> bool {
    let path = Path::new(p);
    !p.is_empty()
        && !p.contains('\\')
        && path.components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn parse_verified(
    payload: &[u8],
    env: &SignatureEnvelope,
    root: &TrustedKeys,
) -> Result<UpdateManifest, UpdateError> {
    verify_detached(UPDATE_DOMAIN, payload, env, root)?;
    let m: UpdateManifest =
        serde_json::from_slice(payload).map_err(|e| UpdateError::Invalid(e.to_string()))?;
    if m.format != "torque-update-v1" || m.rollout_percent > 100 || m.files.is_empty() {
        return Err(UpdateError::Invalid(
            "format, rollout_percent or files".into(),
        ));
    }
    for f in &m.files {
        if !safe_relative(&f.path)
            || f.sha256.len() != 64
            || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(UpdateError::Invalid(format!("bad file entry {}", f.path)));
        }
    }
    Ok(m)
}

/// Device bucket 0..100 from the salted device hash: stable per device.
pub fn bucket(device_hash: &str) -> u8 {
    let d = Sha256::digest(format!("torque-rollout-v1\0{device_hash}").as_bytes());
    (u16::from_be_bytes([d[0], d[1]]) % 100) as u8
}

/// Pure decision for a verified manifest.
pub fn plan(
    m: UpdateManifest,
    installed_version: u64,
    device_hash: &str,
) -> Result<UpdatePlan, UpdateError> {
    if m.rollback {
        return Ok(if m.manifest_version < installed_version {
            UpdatePlan::RollBack(m)
        } else {
            UpdatePlan::Skip("rollback target is not older")
        });
    }
    if m.manifest_version <= installed_version {
        return Err(UpdateError::NotNewer {
            offered: m.manifest_version,
            installed: installed_version,
        });
    }
    if m.paused {
        return Ok(UpdatePlan::Skip("rollout paused"));
    }
    if bucket(device_hash) >= m.rollout_percent {
        return Ok(UpdatePlan::Skip("not in this rollout stage"));
    }
    Ok(UpdatePlan::Install(m))
}

/// Verifies staged files in `dir` against the manifest before anything is
/// installed. Extra files are an error (nothing outside the manifest).
pub fn verify_staged(dir: &Path, m: &UpdateManifest) -> Result<(), UpdateError> {
    for f in &m.files {
        let p = dir.join(&f.path);
        let meta = std::fs::symlink_metadata(&p).map_err(|e| UpdateError::File {
            path: f.path.clone(),
            problem: e.to_string(),
        })?;
        if !meta.is_file() || meta.len() != f.size {
            return Err(UpdateError::File {
                path: f.path.clone(),
                problem: "missing, not a regular file, or wrong size".into(),
            });
        }
        let got = hex::encode(Sha256::digest(std::fs::read(&p).map_err(|e| {
            UpdateError::File {
                path: f.path.clone(),
                problem: e.to_string(),
            }
        })?));
        if !got.eq_ignore_ascii_case(&f.sha256) {
            return Err(UpdateError::File {
                path: f.path.clone(),
                problem: "hash mismatch".into(),
            });
        }
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)
            .map_err(|e| UpdateError::File {
                path: d.display().to_string(),
                problem: e.to_string(),
            })?
            .flatten()
        {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p
                .strip_prefix(dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if !m.files.iter().any(|f| f.path == rel) {
                return Err(UpdateError::File {
                    path: rel,
                    problem: "not listed in the signed manifest".into(),
                });
            }
        }
    }
    Ok(())
}
