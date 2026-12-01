use crate::pack::{PackError, ProfilePack};
use thiserror::Error;
pub use torque_signing::{SignatureEnvelope, TrustedKeys, SIGNATURE_FORMAT};

/// Domain separator for profile packs.
pub const SIGNATURE_DOMAIN: &[u8] = torque_signing::domain::PROFILE_PACK;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SignatureError {
    #[error(transparent)]
    Signature(#[from] torque_signing::SignatureError),
    #[error("signature verified but the pack is invalid: {0}")]
    Pack(#[from] PackError),
}

/// The exact bytes that are signed for a profile pack.
pub fn signed_message(key_id: &str, payload: &[u8]) -> Vec<u8> {
    torque_signing::signed_message(SIGNATURE_DOMAIN, key_id, payload)
}

/// A pack whose signature verified and whose content validated.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedPack {
    pub pack: ProfilePack,
    pub key_id: String,
    /// SHA-256 of the payload bytes, for idempotent re-install checks.
    pub payload_sha256: [u8; 32],
}

/// Verifies first, and only then parses.
pub fn verify_and_parse(
    payload: &[u8],
    envelope: &SignatureEnvelope,
    keys: &TrustedKeys,
) -> Result<VerifiedPack, SignatureError> {
    let payload_sha256 =
        torque_signing::verify_detached(SIGNATURE_DOMAIN, payload, envelope, keys)?;
    let pack = ProfilePack::parse(payload)?;
    Ok(VerifiedPack {
        pack,
        key_id: envelope.key_id.clone(),
        payload_sha256,
    })
}
