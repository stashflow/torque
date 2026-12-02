//! Detached Ed25519 signatures over exact payload bytes.
//!
//! Signed message = `domain || key_id (UTF-8) || 0x00 || payload`. Each kind
//! of signed data has its own domain, so a signature for one kind can never be
//! replayed as another (a profile pack signature is not a valid kill-switch
//! signature). Verification uses `verify_strict`.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use thiserror::Error;

pub const SIGNATURE_FORMAT: &str = "torque-pack-sig-v1";
pub const MAX_PAYLOAD_BYTES: usize = 8 << 20;

/// Domain separators. Adding a new kind of signed data adds a constant here.
pub mod domain {
    pub const PROFILE_PACK: &[u8] = b"torque-profile-pack-v1\0";
    pub const RULE_PACK: &[u8] = b"torque-rule-pack-v1\0";
    pub const KILL_SWITCH: &[u8] = b"torque-killswitch-v1\0";
    pub const UPDATE_MANIFEST: &[u8] = b"torque-update-v1\0";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureEnvelope {
    pub format: String,
    pub algorithm: String,
    pub key_id: String,
    pub signature_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SignatureError {
    #[error("unsupported signature format {0:?}")]
    Format(String),
    #[error("unsupported algorithm {0:?}")]
    Algorithm(String),
    #[error("key id {0:?} is not trusted")]
    UnknownKey(String),
    #[error("signature encoding is invalid")]
    Encoding,
    #[error("signature does not verify")]
    Invalid,
    #[error("payload exceeds the {0}-byte limit")]
    TooLarge(usize),
}

pub fn signed_message(domain: &[u8], key_id: &str, payload: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(domain.len() + key_id.len() + 1 + payload.len());
    m.extend_from_slice(domain);
    m.extend_from_slice(key_id.as_bytes());
    m.push(0);
    m.extend_from_slice(payload);
    m
}

/// Public keys embedded in the client, by key id.
#[derive(Debug, Clone, Default)]
pub struct TrustedKeys {
    keys: BTreeMap<String, VerifyingKey>,
}

impl TrustedKeys {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_hex(&mut self, key_id: &str, public_key_hex: &str) -> Result<(), SignatureError> {
        let bytes: [u8; 32] = hex::decode(public_key_hex)
            .map_err(|_| SignatureError::Encoding)?
            .try_into()
            .map_err(|_| SignatureError::Encoding)?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| SignatureError::Encoding)?;
        self.keys.insert(key_id.to_owned(), key);
        Ok(())
    }
}

/// Verifies `envelope` over `payload` in `domain`. Returns the payload's
/// SHA-256 on success. Callers parse the payload only after this succeeds.
pub fn verify_detached(
    domain: &[u8],
    payload: &[u8],
    envelope: &SignatureEnvelope,
    keys: &TrustedKeys,
) -> Result<[u8; 32], SignatureError> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(SignatureError::TooLarge(MAX_PAYLOAD_BYTES));
    }
    if envelope.format != SIGNATURE_FORMAT {
        return Err(SignatureError::Format(envelope.format.clone()));
    }
    if envelope.algorithm != "ed25519" {
        return Err(SignatureError::Algorithm(envelope.algorithm.clone()));
    }
    let key = keys
        .keys
        .get(&envelope.key_id)
        .ok_or_else(|| SignatureError::UnknownKey(envelope.key_id.clone()))?;
    let sig_bytes: [u8; 64] = hex::decode(&envelope.signature_hex)
        .map_err(|_| SignatureError::Encoding)?
        .try_into()
        .map_err(|_| SignatureError::Encoding)?;
    key.verify_strict(
        &signed_message(domain, &envelope.key_id, payload),
        &Signature::from_bytes(&sig_bytes),
    )
    .map_err(|_| SignatureError::Invalid)?;
    let digest = Sha256::digest(payload);
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_slice());
    Ok(out)
}
