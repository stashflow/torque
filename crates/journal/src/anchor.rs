//! Head anchoring: closes the "trailing records removed" gap of a bare hash
//! chain. After each durable append the service writes `(seq, hash)` of the
//! head to a second store (U-JRN-3: which store and its ACL are still open).
//! On open, the journal must contain that exact record; fewer records or a
//! different hash at that sequence means truncation or rollback.

use crate::ChainedRecord;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadAnchor {
    pub seq: u64,
    #[serde(with = "hex32")]
    pub hash: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorCheck {
    /// The anchored record is present with the same hash (the journal may
    /// legitimately continue past it, e.g. a crash after append but before
    /// the anchor write).
    Consistent,
    /// No anchor was stored yet (first run).
    NoAnchor,
    /// The journal ends before the anchored sequence.
    Truncated {
        anchored_seq: u64,
        journal_last_seq: Option<u64>,
    },
    /// The record at the anchored sequence has a different hash.
    Diverged { seq: u64 },
}

pub fn anchor_of(records: &[ChainedRecord]) -> Option<HeadAnchor> {
    records.last().map(|r| HeadAnchor {
        seq: r.seq,
        hash: r.hash,
    })
}

pub fn check_anchor(records: &[ChainedRecord], anchor: Option<HeadAnchor>) -> AnchorCheck {
    let Some(a) = anchor else {
        return AnchorCheck::NoAnchor;
    };
    match records.iter().find(|r| r.seq == a.seq) {
        Some(r) if r.hash == a.hash => AnchorCheck::Consistent,
        Some(_) => AnchorCheck::Diverged { seq: a.seq },
        None => AnchorCheck::Truncated {
            anchored_seq: a.seq,
            journal_last_seq: records.last().map(|r| r.seq),
        },
    }
}

mod hex32 {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&hex::encode(v))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let s = String::deserialize(d)?;
        if s.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(serde::de::Error::custom(
                "anchor hash must be lowercase hex",
            ));
        }
        hex::decode(&s)
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| serde::de::Error::custom("anchor hash must be 32 bytes of hex"))
    }
}
