//! Change Ledger (D1.2): the user-visible "what, when, why, how to undo" view
//! of the journal. Pure: derived from records, never stored separately, so it
//! cannot disagree with what actually happened.

use crate::record::{ChainedRecord, RecordBody, TxnId, UnixMillis};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerStatus {
    /// Journaled; apply outcome not recorded (crash window).
    Pending,
    /// Applied and verified; in effect.
    Active,
    /// Applied but verification failed (it is then reverted).
    VerifyFailed,
    Reverted,
    /// A revert failed; manual action may be needed.
    RevertFailed,
    /// Made permanent by explicit user action (purged); cannot be undone.
    Finalized,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub txn_id: TxnId,
    pub actuator_id: String,
    pub target: String,
    pub before: serde_json::Value,
    pub after: serde_json::Value,
    /// Localization key; `None` only for records written before P0B.
    pub why_key: Option<String>,
    pub changed_at: UnixMillis,
    pub status: LedgerStatus,
    /// Reason recorded with the revert, or the revert error.
    pub status_detail: Option<String>,
    pub status_at: UnixMillis,
    /// Present while the change can be undone from the UI.
    pub undo_token: Option<String>,
}

pub fn undo_token(txn_id: TxnId) -> String {
    format!("txn:{txn_id}")
}

/// Builds the ledger, oldest change first.
pub fn build_ledger(records: &[ChainedRecord]) -> Vec<LedgerEntry> {
    let mut entries: BTreeMap<TxnId, LedgerEntry> = BTreeMap::new();
    for rec in records {
        match &rec.body {
            RecordBody::TxnBegin(b) => {
                entries.insert(
                    b.txn_id,
                    LedgerEntry {
                        txn_id: b.txn_id,
                        actuator_id: b.actuator_id.clone(),
                        target: b.target.clone(),
                        before: b.prior_state.clone(),
                        after: b.intended_state.clone(),
                        why_key: b.why_key.clone(),
                        changed_at: b.created_at,
                        status: LedgerStatus::Pending,
                        status_detail: None,
                        status_at: b.created_at,
                        undo_token: Some(undo_token(b.txn_id)),
                    },
                );
            }
            RecordBody::TxnVerified {
                txn_id,
                ok,
                detail,
                at,
            } => {
                if let Some(e) = entries.get_mut(txn_id) {
                    e.status = if *ok {
                        LedgerStatus::Active
                    } else {
                        LedgerStatus::VerifyFailed
                    };
                    e.status_detail = (!detail.is_empty()).then(|| detail.clone());
                    e.status_at = *at;
                }
            }
            RecordBody::TxnReverted { txn_id, reason, at } => {
                if let Some(e) = entries.get_mut(txn_id) {
                    e.status = LedgerStatus::Reverted;
                    e.status_detail = Some(reason.clone());
                    e.status_at = *at;
                    e.undo_token = None;
                }
            }
            RecordBody::TxnFinalized { txn_id, reason, at } => {
                if let Some(e) = entries.get_mut(txn_id) {
                    e.status = LedgerStatus::Finalized;
                    e.status_detail = Some(reason.clone());
                    e.status_at = *at;
                    e.undo_token = None;
                }
            }
            RecordBody::TxnRevertFailed { txn_id, error, at } => {
                if let Some(e) = entries.get_mut(txn_id) {
                    e.status = LedgerStatus::RevertFailed;
                    e.status_detail = Some(error.clone());
                    e.status_at = *at;
                }
            }
            _ => {}
        }
    }
    entries.into_values().collect()
}

/// Exportable JSON (D1.2 "exportable"). Contains only what the journal holds:
/// actuator ids, targets and setting values; no user identity.
pub fn export_json(entries: &[LedgerEntry]) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&serde_json::json!({
        "format": "torque-change-ledger-v1",
        "entries": entries,
    }))
}
