//! Offline license validation (A9.1). No network is needed after activation:
//! the token is verified with an embedded public key and bound to this
//! device's salted hash. Revocation lists are applied when fetched (signed,
//! strictly monotonic); without one, a valid token stays valid.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use thiserror::Error;
use torque_signing::{verify_detached, SignatureEnvelope, TrustedKeys};

/// Domains match `cloud/src/crypto.ts`.
pub const LICENSE_DOMAIN: &[u8] = b"torque-license-v1\0";
pub const REVOCATION_DOMAIN: &[u8] = b"torque-revocation-v1\0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedBlob {
    pub payload_hex: String,
    pub signature: SignatureEnvelope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LicensePayload {
    pub format: String,
    pub license_id: String,
    pub device_hash: String,
    pub issued_at: String,
    pub max_activations: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevocationList {
    pub format: String,
    pub version: u64,
    pub revoked_license_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LicenseError {
    #[error(transparent)]
    Signature(#[from] torque_signing::SignatureError),
    #[error("payload is not valid hex/JSON: {0}")]
    Payload(String),
    #[error("unsupported format {0}")]
    Format(String),
    #[error("token belongs to a different device")]
    WrongDevice,
    #[error("revocation list version {offered} is not newer than {current}")]
    NotNewer { offered: u64, current: u64 },
}

/// Salted device hash. `identifiers` are stable machine identifiers chosen by
/// the client (never sent raw); the salt is per-product and embedded.
pub fn device_hash(salt: &[u8], identifiers: &[&str]) -> String {
    let mut h = Sha256::new();
    h.update(b"torque-device-v1\0");
    h.update(salt);
    for id in identifiers {
        h.update([0u8]);
        h.update(id.as_bytes());
    }
    hex::encode(h.finalize())
}

fn decode<T: for<'de> Deserialize<'de>>(
    blob: &SignedBlob,
    dom: &[u8],
    keys: &TrustedKeys,
) -> Result<T, LicenseError> {
    let bytes = hex::decode(&blob.payload_hex).map_err(|e| LicenseError::Payload(e.to_string()))?;
    verify_detached(dom, &bytes, &blob.signature, keys)?;
    serde_json::from_slice(&bytes).map_err(|e| LicenseError::Payload(e.to_string()))
}

pub fn verify_token(
    token: &SignedBlob,
    keys: &TrustedKeys,
    this_device: &str,
) -> Result<LicensePayload, LicenseError> {
    let p: LicensePayload = decode(token, LICENSE_DOMAIN, keys)?;
    if p.format != "torque-license-v1" {
        return Err(LicenseError::Format(p.format));
    }
    if p.device_hash != this_device {
        return Err(LicenseError::WrongDevice);
    }
    Ok(p)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revocations {
    version: Option<u64>,
    ids: BTreeSet<String>,
}

impl Revocations {
    pub fn apply_signed(
        &mut self,
        blob: &SignedBlob,
        keys: &TrustedKeys,
    ) -> Result<(), LicenseError> {
        let l: RevocationList = decode(blob, REVOCATION_DOMAIN, keys)?;
        if l.format != "torque-revocation-v1" {
            return Err(LicenseError::Format(l.format));
        }
        if let Some(cur) = self.version {
            if l.version <= cur {
                return Err(LicenseError::NotNewer {
                    offered: l.version,
                    current: cur,
                });
            }
        }
        self.version = Some(l.version);
        self.ids = l.revoked_license_ids.into_iter().collect();
        Ok(())
    }

    pub fn is_revoked(&self, license_id: &str) -> bool {
        self.ids.contains(license_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenseStatus {
    Licensed(LicensePayload),
    Revoked,
    Invalid(LicenseError),
}

pub fn status(
    token: &SignedBlob,
    keys: &TrustedKeys,
    this_device: &str,
    rev: &Revocations,
) -> LicenseStatus {
    match verify_token(token, keys, this_device) {
        Ok(p) if rev.is_revoked(&p.license_id) => LicenseStatus::Revoked,
        Ok(p) => LicenseStatus::Licensed(p),
        Err(e) => LicenseStatus::Invalid(e),
    }
}
