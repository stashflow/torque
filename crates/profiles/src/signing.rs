use crate::pack::{PackError, ProfilePack};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use thiserror::Error;

/// Domain separator prepended to every signed message.
pub const SIGNATURE_DOMAIN: &[u8] = b"torque-profile-pack-v1\0";
pub const SIGNATURE_FORMAT: &str = "torque-pack-sig-v1";

/// Detached signature stored next to the payload file.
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
    #[error("signature verified but the pack is invalid: {0}")]
    Pack(#[from] PackError),
    #[error("payload exceeds the {0}-byte limit")]
    TooLarge(usize),
}

/// The exact bytes that are signed:
/// `SIGNATURE_DOMAIN || key_id (UTF-8) || 0x00 || payload`.
pub fn signed_message(key_id: &str, payload: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(SIGNATURE_DOMAIN.len() + key_id.len() + 1 + payload.len());
    m.extend_from_slice(SIGNATURE_DOMAIN);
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

/// A pack whose signature verified and whose content validated.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedPack {
    pub pack: ProfilePack,
    pub key_id: String,
    /// SHA-256 of the payload bytes, for idempotent re-install checks.
    pub payload_sha256: [u8; 32],
}

pub const MAX_PAYLOAD_BYTES: usize = 8 << 20;

/// Verifies first (using `verify_strict`, which rejects malleable signatures
/// and small-order keys), and only then parses.
pub fn verify_and_parse(
    payload: &[u8],
    envelope: &SignatureEnvelope,
    keys: &TrustedKeys,
) -> Result<VerifiedPack, SignatureError> {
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
    let sig = Signature::from_bytes(&sig_bytes);
    key.verify_strict(&signed_message(&envelope.key_id, payload), &sig)
        .map_err(|_| SignatureError::Invalid)?;
    let pack = ProfilePack::parse(payload)?;
    let digest = Sha256::digest(payload);
    let mut payload_sha256 = [0u8; 32];
    payload_sha256.copy_from_slice(digest.as_slice());
    Ok(VerifiedPack {
        pack,
        key_id: envelope.key_id.clone(),
        payload_sha256,
    })
}
