use crate::record::{ChainedRecord, QuarantineScope, RecordBody, SessionId, TxnBegin, TxnId};
use std::collections::{BTreeMap, BTreeSet};

/// Where an active (not yet reverted) transaction got to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxnPhase {
    /// Begin record durable; apply may or may not have run (crash window).
    Begun,
    Applied,
    Verified,
    VerifyFailed,
    /// A revert was attempted and failed; needs retry or manual action.
    RevertFailed {
        error: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveTxn {
    pub begin_seq: u64,
    pub begin: TxnBegin,
    pub phase: TxnPhase,
}

/// The state implied by a sequence of records. Produced only by [`replay`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JournalState {
    /// Session started but not ended. On service start this means a crash.
    pub open_session: Option<SessionId>,
    pub active: BTreeMap<TxnId, ActiveTxn>,
    pub reverted: BTreeSet<TxnId>,
    pub finalized: BTreeSet<TxnId>,
    pub quarantined: BTreeSet<QuarantineScope>,
    pub safe_mode: bool,
    pub next_txn_id: TxnId,
    pub next_session_id: SessionId,
    /// Records whose referenced txn did not exist when they appeared. A
    /// well-behaved writer never produces these; they are surfaced, not hidden.
    pub orphan_record_seqs: Vec<u64>,
    /// Irreversible operations begun but not ended (crash window).
    pub pending_irreversible: BTreeMap<u64, String>,
    pub next_irreversible_id: u64,
}

impl JournalState {
    /// Active transactions newest-first: the order in which they must be undone.
    pub fn undo_order(&self) -> Vec<&ActiveTxn> {
        let mut v: Vec<&ActiveTxn> = self.active.values().collect();
        v.sort_by_key(|t| std::cmp::Reverse(t.begin_seq));
        v
    }
}

/// Pure fold from records to state.
pub fn replay(records: &[ChainedRecord]) -> JournalState {
    let mut st = JournalState::default();
    for rec in records {
        match &rec.body {
            RecordBody::SessionStart { session_id, .. } => {
                st.open_session = Some(*session_id);
                st.next_session_id = st.next_session_id.max(session_id.saturating_add(1));
            }
            RecordBody::SessionEnd { session_id, .. } => {
                if st.open_session == Some(*session_id) {
                    st.open_session = None;
                } else {
                    st.orphan_record_seqs.push(rec.seq);
                }
            }
            RecordBody::TxnBegin(begin) => {
                st.next_txn_id = st.next_txn_id.max(begin.txn_id.saturating_add(1));
                if st.active.contains_key(&begin.txn_id)
                    || st.reverted.contains(&begin.txn_id)
                    || st.finalized.contains(&begin.txn_id)
                {
                    st.orphan_record_seqs.push(rec.seq);
                } else {
                    st.active.insert(
                        begin.txn_id,
                        ActiveTxn {
                            begin_seq: rec.seq,
                            begin: begin.clone(),
                            phase: TxnPhase::Begun,
                        },
                    );
                }
            }
            RecordBody::TxnApplied { txn_id, .. } => {
                set_phase(&mut st, rec.seq, *txn_id, TxnPhase::Applied);
            }
            RecordBody::TxnVerified { txn_id, ok, .. } => {
                let phase = if *ok {
                    TxnPhase::Verified
                } else {
                    TxnPhase::VerifyFailed
                };
                set_phase(&mut st, rec.seq, *txn_id, phase);
            }
            RecordBody::TxnReverted { txn_id, .. } => {
                if st.active.remove(txn_id).is_some() {
                    st.reverted.insert(*txn_id);
                } else {
                    st.orphan_record_seqs.push(rec.seq);
                }
            }
            RecordBody::TxnRevertFailed { txn_id, error, .. } => {
                set_phase(
                    &mut st,
                    rec.seq,
                    *txn_id,
                    TxnPhase::RevertFailed {
                        error: error.clone(),
                    },
                );
            }
            RecordBody::Quarantined { scope, .. } => {
                st.quarantined.insert(scope.clone());
            }
            RecordBody::QuarantineLifted { scope, .. } => {
                st.quarantined.remove(scope);
            }
            RecordBody::TxnFinalized { txn_id, .. } => {
                if st.active.remove(txn_id).is_some() {
                    st.finalized.insert(*txn_id);
                } else {
                    st.orphan_record_seqs.push(rec.seq);
                }
            }
            RecordBody::IrreversibleBegin {
                op_id, description, ..
            } => {
                st.next_irreversible_id = st.next_irreversible_id.max(op_id.saturating_add(1));
                st.pending_irreversible.insert(*op_id, description.clone());
            }
            RecordBody::IrreversibleEnd { op_id, .. } => {
                if st.pending_irreversible.remove(op_id).is_none() {
                    st.orphan_record_seqs.push(rec.seq);
                }
            }
            RecordBody::SafeModeEntered { .. } => st.safe_mode = true,
            RecordBody::SafeModeExited { .. } => st.safe_mode = false,
        }
    }
    st
}

fn set_phase(st: &mut JournalState, seq: u64, txn_id: TxnId, phase: TxnPhase) {
    match st.active.get_mut(&txn_id) {
        Some(t) => t.phase = phase,
        None => st.orphan_record_seqs.push(seq),
    }
}

/// What the service must do on start (A6.3).
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveryPlan {
    /// The session that never recorded `session_end`, if any.
    pub crashed_session: Option<SessionId>,
    /// Transactions to revert, newest first. Empty when no crash was detected.
    pub revert: Vec<ActiveTxn>,
    /// True when Safe Mode must be entered after reverting.
    pub enter_safe_mode: bool,
}

impl RecoveryPlan {
    /// Pure decision. A crash reverts *all* active transactions, including ones
    /// from earlier, cleanly ended sessions, as A6.3 specifies.
    pub fn from_state(st: &JournalState) -> Self {
        match st.open_session {
            Some(sid) => Self {
                crashed_session: Some(sid),
                revert: st.undo_order().into_iter().cloned().collect(),
                enter_safe_mode: true,
            },
            None => Self {
                crashed_session: None,
                revert: Vec::new(),
                enter_safe_mode: false,
            },
        }
    }
}
