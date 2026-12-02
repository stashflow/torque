//! Torque change journal (master prompt A6).
//!
//! * Write-ahead: [`Journal::append`] returns only after the record is durable
//!   (`Storage::append_durable`), so callers apply a change strictly after its
//!   record exists.
//! * Append-only, hash-chained: every record stores the SHA-256 of
//!   `DOMAIN || prev_hash || seq (LE u64) || raw body bytes`. Any edit, deletion,
//!   reordering or insertion breaks the chain and is reported on open.
//! * Crash recovery: an incomplete final line (crash during append) is the only
//!   defect tolerated; it is truncated (or, if it is a complete valid record
//!   missing only its newline, repaired) and reported. Every other defect
//!   fails closed with [`JournalError::Integrity`].
//! * Known limit: a hash chain alone cannot detect removal of whole records
//!   from the *end* of the file; [`anchor`] detects it when the head is
//!   anchored in a second store (the store itself is U-JRN-3).
//! * Replay is a pure fold ([`replay`]) from records to [`JournalState`].

pub mod anchor;
pub mod ledger;
mod record;
mod replay;
mod storage;

pub use record::{
    ChainedRecord, QuarantineScope, RecordBody, SessionId, TxnBegin, TxnId, UnixMillis,
};
pub use replay::{replay, ActiveTxn, JournalState, RecoveryPlan, TxnPhase};
pub use storage::{FileStorage, MemFault, MemStorage, Storage};

use sha2::{Digest, Sha256};
use std::io;
use thiserror::Error;

/// Domain separator for the record hash; bump the version if the format changes.
pub const HASH_DOMAIN: &[u8] = b"torque-journal-v1\0";

/// `prev_hash` of the first record.
pub const GENESIS_HASH: [u8; 32] = [0u8; 32];

#[derive(Debug, Error)]
pub enum JournalError {
    #[error("journal storage I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("journal integrity violation at line {line}: {kind}")]
    Integrity { line: usize, kind: IntegrityFault },
    #[error("record body could not be serialized: {0}")]
    Serialize(serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IntegrityFault {
    #[error("line is not a valid record envelope")]
    MalformedEnvelope,
    #[error("record body does not decode as a known record kind")]
    MalformedBody,
    #[error("sequence number {found} where {expected} was expected")]
    SequenceGap { expected: u64, found: u64 },
    #[error("prev_hash does not match the previous record's hash")]
    ChainBroken,
    #[error("stored hash does not match the recomputed hash")]
    HashMismatch,
    #[error("hash field is not 32 bytes of hex")]
    BadHashEncoding,
    #[error("journal is not valid UTF-8")]
    NotUtf8,
}

/// What [`Journal::open`] found and did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenReport {
    pub records_verified: u64,
    /// Bytes of an incomplete trailing record that were truncated. Such a record
    /// was never acknowledged as durable, so its change was never applied.
    pub torn_tail_bytes_truncated: u64,
    /// The final record was complete and chain-valid but lacked its trailing
    /// newline; it was kept and the newline restored.
    pub tail_newline_repaired: bool,
}

/// Computes the chained hash of one record.
pub fn record_hash(prev_hash: &[u8; 32], seq: u64, body_bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(HASH_DOMAIN);
    hasher.update(prev_hash);
    hasher.update(seq.to_le_bytes());
    hasher.update(body_bytes);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_slice());
    out
}

/// The journal over some durable [`Storage`].
#[derive(Debug)]
pub struct Journal<S: Storage> {
    storage: S,
    records: Vec<ChainedRecord>,
    last_hash: [u8; 32],
}

impl<S: Storage> Journal<S> {
    /// Opens a journal, verifying the full hash chain.
    pub fn open(mut storage: S) -> Result<(Self, OpenReport), JournalError> {
        let bytes = storage.read_all()?;
        let parsed = parse_and_verify(&bytes)?;
        let mut report = OpenReport {
            records_verified: parsed.records.len() as u64,
            torn_tail_bytes_truncated: 0,
            tail_newline_repaired: false,
        };
        if parsed.tail_repaired {
            storage.append_durable(b"\n")?;
            report.tail_newline_repaired = true;
        } else if parsed.valid_len < bytes.len() {
            report.torn_tail_bytes_truncated = (bytes.len() - parsed.valid_len) as u64;
            storage.truncate(parsed.valid_len as u64)?;
        }
        let last_hash = parsed.records.last().map_or(GENESIS_HASH, |r| r.hash);
        Ok((
            Self {
                storage,
                records: parsed.records,
                last_hash,
            },
            report,
        ))
    }

    /// Durably appends one record. When this returns `Ok`, the record survives
    /// a crash or power loss (to the extent the storage's durability primitive
    /// guarantees; see docs/UNVERIFIED.md U-JRN-1).
    pub fn append(&mut self, body: RecordBody) -> Result<&ChainedRecord, JournalError> {
        let seq = self.records.len() as u64;
        let body_text = serde_json::to_string(&body).map_err(JournalError::Serialize)?;
        let hash = record_hash(&self.last_hash, seq, body_text.as_bytes());
        let line = record::encode_line(seq, &self.last_hash, &hash, &body_text)
            .map_err(JournalError::Serialize)?;
        self.storage.append_durable(line.as_bytes())?;
        self.records.push(ChainedRecord {
            seq,
            prev_hash: self.last_hash,
            hash,
            body,
        });
        self.last_hash = hash;
        Ok(self
            .records
            .last()
            .ok_or_else(|| io::Error::other("record vanished immediately after push"))?)
    }

    pub fn records(&self) -> &[ChainedRecord] {
        &self.records
    }

    pub fn state(&self) -> JournalState {
        replay(&self.records)
    }

    pub fn head_hash(&self) -> [u8; 32] {
        self.last_hash
    }

    pub fn into_storage(self) -> S {
        self.storage
    }

    pub fn storage_mut(&mut self) -> &mut S {
        &mut self.storage
    }
}

struct Parsed {
    records: Vec<ChainedRecord>,
    valid_len: usize,
    tail_repaired: bool,
}

fn parse_and_verify(bytes: &[u8]) -> Result<Parsed, JournalError> {
    let mut records = Vec::new();
    let mut prev = GENESIS_HASH;
    let mut offset = 0usize;
    let mut line_no = 0usize;
    while offset < bytes.len() {
        line_no += 1;
        let rest = &bytes[offset..];
        let Some(nl) = rest.iter().position(|&b| b == b'\n') else {
            // No terminating newline: the final append was interrupted. If the
            // bytes still form the complete, chain-valid next record, keep it
            // (keeping a begin whose apply never ran is safe: its revert
            // restores the state it already has). Otherwise drop it.
            let tail = std::str::from_utf8(rest)
                .ok()
                .and_then(|t| record::decode_line(t, records.len() as u64, &prev).ok());
            if let Some(rec) = tail {
                records.push(rec);
                return Ok(Parsed {
                    records,
                    valid_len: bytes.len(),
                    tail_repaired: true,
                });
            }
            break;
        };
        let line = &rest[..nl];
        let text = std::str::from_utf8(line).map_err(|_| JournalError::Integrity {
            line: line_no,
            kind: IntegrityFault::NotUtf8,
        })?;
        let rec = record::decode_line(text, records.len() as u64, &prev).map_err(|kind| {
            JournalError::Integrity {
                line: line_no,
                kind,
            }
        })?;
        prev = rec.hash;
        records.push(rec);
        offset += nl + 1;
    }
    Ok(Parsed {
        records,
        valid_len: offset,
        tail_repaired: false,
    })
}
