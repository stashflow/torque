//! Playlists (D2): one-click mode stacks (Competitive, Balanced, Quality,
//! Quiet, Battery) made only of existing actuators. Starting a playlist is
//! atomic: if any change is refused or fails, everything already applied by
//! it is reverted newest-first and the error is returned. Stopping reverts
//! the playlist's own transactions only. Every playlist needs A/B receipts
//! before it may claim anything (claims live in its feature manifest).

use serde::{Deserialize, Serialize};
use torque_actuator::{
    ActuationContext, ApplyOutcome, ChangeRequest, Engine, EngineError, RevertOutcome,
};
use torque_journal::{Storage, TxnId};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name_key: String,
    #[serde(skip)]
    pub changes: Vec<ChangeRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivePlaylist {
    pub id: String,
    /// Transactions this playlist applied, in order.
    pub txns: Vec<TxnId>,
}

#[derive(Debug)]
pub struct PlaylistError {
    pub failed_index: usize,
    pub error: String,
    /// Transactions reverted during rollback and any rollback failures.
    pub rolled_back: Vec<TxnId>,
    pub rollback_failures: Vec<(TxnId, String)>,
}

impl std::fmt::Display for PlaylistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "change {} failed: {}", self.failed_index, self.error)
    }
}

fn rollback<S: Storage>(
    engine: &mut Engine<S>,
    txns: &[TxnId],
) -> (Vec<TxnId>, Vec<(TxnId, String)>) {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for t in txns.iter().rev() {
        match engine.revert_txn(*t) {
            Ok(RevertOutcome::Restored) => ok.push(*t),
            Ok(RevertOutcome::Failed { error }) => bad.push((*t, error)),
            Err(e) => bad.push((*t, e.to_string())),
        }
    }
    (ok, bad)
}

pub fn start<S: Storage>(
    engine: &mut Engine<S>,
    p: &Playlist,
    ctx: &ActuationContext<'_>,
) -> Result<ActivePlaylist, PlaylistError> {
    let mut txns = Vec::new();
    for (i, c) in p.changes.iter().enumerate() {
        let err = match engine.apply_change(c, ctx) {
            Ok(ApplyOutcome::Applied { txn_id }) => {
                txns.push(txn_id);
                continue;
            }
            Ok(ApplyOutcome::AlreadyInState) => continue,
            Ok(other) => format!("{other:?}"),
            Err(e) => e.to_string(),
        };
        let (rolled_back, rollback_failures) = rollback(engine, &txns);
        return Err(PlaylistError {
            failed_index: i,
            error: err,
            rolled_back,
            rollback_failures,
        });
    }
    Ok(ActivePlaylist {
        id: p.id.clone(),
        txns,
    })
}

pub fn stop<S: Storage>(
    engine: &mut Engine<S>,
    a: ActivePlaylist,
) -> Result<Vec<(TxnId, String)>, EngineError> {
    let active = engine.journal().state().active;
    let still: Vec<TxnId> = a
        .txns
        .into_iter()
        .filter(|t| active.contains_key(t))
        .collect();
    Ok(rollback(engine, &still).1)
}
