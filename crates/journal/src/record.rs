use crate::{record_hash, IntegrityFault};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub type TxnId = u64;
pub type SessionId = u64;
/// Milliseconds since the Unix epoch, supplied by the caller's clock.
pub type UnixMillis = u64;

/// The scope a quarantine applies to (A6.2: "for that hardware/game").
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct QuarantineScope {
    pub actuator_id: String,
    /// Opaque hardware-class key produced by the capability layer.
    pub hardware_key: String,
    /// Game title key, or `None` for a system-wide actuator.
    pub title_key: Option<String>,
}

/// The write-ahead record written before any change (A6.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TxnBegin {
    pub txn_id: TxnId,
    pub session_id: SessionId,
    pub actuator_id: String,
    /// Human-readable description of the changed target.
    pub target: String,
    /// Snapshot taken immediately before apply; revert replays exactly this.
    pub prior_state: serde_json::Value,
    pub intended_state: serde_json::Value,
    /// Identifier of the verification procedure the actuator uses.
    pub verifier: String,
    pub created_at: UnixMillis,
    /// Localization key for the Change Ledger's "why". `None` only in records
    /// written before P0B.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_key: Option<String>,
}

/// Every record kind. Unknown kinds fail closed on open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordBody {
    SessionStart {
        session_id: SessionId,
        at: UnixMillis,
    },
    SessionEnd {
        session_id: SessionId,
        at: UnixMillis,
    },
    TxnBegin(TxnBegin),
    /// The actuator's apply call returned success.
    TxnApplied {
        txn_id: TxnId,
        at: UnixMillis,
    },
    TxnVerified {
        txn_id: TxnId,
        ok: bool,
        detail: String,
        at: UnixMillis,
    },
    /// prior_state was restored and confirmed by read-back.
    TxnReverted {
        txn_id: TxnId,
        reason: String,
        at: UnixMillis,
    },
    /// Revert was attempted and failed; the transaction stays active and is
    /// surfaced to the user with manual instructions.
    TxnRevertFailed {
        txn_id: TxnId,
        error: String,
        at: UnixMillis,
    },
    Quarantined {
        scope: QuarantineScope,
        reason: String,
        at: UnixMillis,
    },
    QuarantineLifted {
        scope: QuarantineScope,
        at: UnixMillis,
    },
    SafeModeEntered {
        reason: String,
        at: UnixMillis,
    },
    SafeModeExited {
        at: UnixMillis,
    },
    /// The change became permanent by explicit user action (Clean Sweep
    /// purge of a quarantined item); it leaves the active set.
    TxnFinalized {
        txn_id: TxnId,
        reason: String,
        at: UnixMillis,
    },
    /// Durable intent to perform an irreversible operation (only Clean Sweep
    /// purge exists). Written before the operation; policy-checked.
    IrreversibleBegin {
        op_id: u64,
        description: String,
        at: UnixMillis,
    },
    /// Outcome of an irreversible operation: "done", "failed: …", or
    /// "interrupted" (recorded at startup after a crash).
    IrreversibleEnd {
        op_id: u64,
        outcome: String,
        at: UnixMillis,
    },
}

/// A record together with its position in the hash chain.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainedRecord {
    pub seq: u64,
    pub prev_hash: [u8; 32],
    pub hash: [u8; 32],
    pub body: RecordBody,
}

#[derive(Serialize)]
struct EnvelopeOut<'a> {
    seq: u64,
    prev: String,
    hash: String,
    body: &'a RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnvelopeIn<'a> {
    seq: u64,
    prev: String,
    hash: String,
    #[serde(borrow)]
    body: &'a RawValue,
}

pub(crate) fn encode_line(
    seq: u64,
    prev: &[u8; 32],
    hash: &[u8; 32],
    body: &str,
) -> Result<String, serde_json::Error> {
    let raw = RawValue::from_string(body.to_owned())?;
    let env = EnvelopeOut {
        seq,
        prev: hex::encode(prev),
        hash: hex::encode(hash),
        body: &raw,
    };
    let mut line = serde_json::to_string(&env)?;
    line.push('\n');
    Ok(line)
}

/// Canonical form only: exactly 64 lowercase hex digits, so every byte of the
/// file is covered by the integrity checks.
fn decode_hash(text: &str) -> Result<[u8; 32], IntegrityFault> {
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(IntegrityFault::BadHashEncoding);
    }
    let bytes = hex::decode(text).map_err(|_| IntegrityFault::BadHashEncoding)?;
    bytes
        .try_into()
        .map_err(|_| IntegrityFault::BadHashEncoding)
}

pub(crate) fn decode_line(
    line: &str,
    expected_seq: u64,
    expected_prev: &[u8; 32],
) -> Result<ChainedRecord, IntegrityFault> {
    let env: EnvelopeIn<'_> =
        serde_json::from_str(line).map_err(|_| IntegrityFault::MalformedEnvelope)?;
    if env.seq != expected_seq {
        return Err(IntegrityFault::SequenceGap {
            expected: expected_seq,
            found: env.seq,
        });
    }
    let prev = decode_hash(&env.prev)?;
    if &prev != expected_prev {
        return Err(IntegrityFault::ChainBroken);
    }
    let stored = decode_hash(&env.hash)?;
    let recomputed = record_hash(&prev, env.seq, env.body.get().as_bytes());
    if stored != recomputed {
        return Err(IntegrityFault::HashMismatch);
    }
    let body: RecordBody =
        serde_json::from_str(env.body.get()).map_err(|_| IntegrityFault::MalformedBody)?;
    Ok(ChainedRecord {
        seq: env.seq,
        prev_hash: prev,
        hash: stored,
        body,
    })
}
