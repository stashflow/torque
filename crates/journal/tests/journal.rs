#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;
use serde_json::json;
use torque_journal::*;

fn begin(txn_id: TxnId, session_id: SessionId) -> RecordBody {
    RecordBody::TxnBegin(TxnBegin {
        txn_id,
        session_id,
        actuator_id: "sim.setting".into(),
        target: format!("sim key {txn_id}"),
        prior_state: json!({"value": txn_id}),
        intended_state: json!({"value": txn_id + 100}),
        verifier: "readback-eq".into(),
        created_at: 1_000 + txn_id,
        why_key: Some("test.why".into()),
    })
}

fn sample_journal() -> MemStorage {
    let (mut j, _) = Journal::open(MemStorage::new()).unwrap();
    j.append(RecordBody::SessionStart {
        session_id: 0,
        at: 1,
    })
    .unwrap();
    j.append(begin(0, 0)).unwrap();
    j.append(RecordBody::TxnApplied { txn_id: 0, at: 2 })
        .unwrap();
    j.append(RecordBody::TxnVerified {
        txn_id: 0,
        ok: true,
        detail: String::new(),
        at: 3,
    })
    .unwrap();
    j.append(RecordBody::SessionEnd {
        session_id: 0,
        at: 4,
    })
    .unwrap();
    j.into_storage()
}

#[test]
fn reopen_verifies_chain_and_reproduces_state() {
    let storage = sample_journal();
    let (j, report) = Journal::open(storage).unwrap();
    assert_eq!(report.records_verified, 5);
    assert_eq!(report.torn_tail_bytes_truncated, 0);
    let st = j.state();
    assert_eq!(st.open_session, None);
    assert_eq!(st.active.len(), 1);
    assert_eq!(st.active[&0].phase, TxnPhase::Verified);
    assert_eq!(st.next_txn_id, 1);
    assert_eq!(st.next_session_id, 1);
}

#[test]
fn file_storage_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.log");
    {
        let (mut j, _) = Journal::open(FileStorage::open(&path).unwrap()).unwrap();
        j.append(RecordBody::SessionStart {
            session_id: 0,
            at: 1,
        })
        .unwrap();
        j.append(begin(0, 0)).unwrap();
    }
    let (j, report) = Journal::open(FileStorage::open(&path).unwrap()).unwrap();
    assert_eq!(report.records_verified, 2);
    assert_eq!(j.state().open_session, Some(0));
}

#[test]
fn torn_tail_is_truncated_and_change_was_never_acknowledged() {
    let storage = sample_journal();
    let len_before = storage.bytes().len();
    storage.inject(MemFault::TornWrite(17));
    let (mut j, _) = Journal::open(storage).unwrap();
    assert!(
        j.append(begin(1, 1)).is_err(),
        "torn append must not report success"
    );
    let storage = j.into_storage();
    assert_eq!(storage.bytes().len(), len_before + 17);

    let (j, report) = Journal::open(storage).unwrap();
    assert_eq!(report.torn_tail_bytes_truncated, 17);
    assert_eq!(j.records().len(), 5);
    assert!(!j.state().active.contains_key(&1));
    assert_eq!(j.into_storage().bytes().len(), len_before);
}

#[test]
fn failed_append_leaves_journal_unchanged() {
    let storage = sample_journal();
    storage.inject(MemFault::FailBeforeWrite);
    let (mut j, _) = Journal::open(storage).unwrap();
    let head = j.head_hash();
    assert!(j.append(begin(1, 1)).is_err());
    assert_eq!(j.head_hash(), head);
    assert_eq!(j.records().len(), 5);
}

fn lines(storage: &MemStorage) -> Vec<String> {
    String::from_utf8(storage.bytes())
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn from_lines(lines: &[String]) -> MemStorage {
    let mut s = lines.join("\n");
    s.push('\n');
    MemStorage::from_bytes(s.into_bytes())
}

fn integrity_fault(storage: MemStorage) -> IntegrityFault {
    match Journal::open(storage) {
        Err(JournalError::Integrity { kind, .. }) => kind,
        other => panic!("expected integrity error, got {other:?}"),
    }
}

#[test]
fn edited_body_is_detected() {
    let mut l = lines(&sample_journal());
    l[1] = l[1].replace("\"value\":100", "\"value\":999");
    assert_eq!(
        integrity_fault(from_lines(&l)),
        IntegrityFault::HashMismatch
    );
}

#[test]
fn deleted_record_is_detected() {
    let mut l = lines(&sample_journal());
    l.remove(2);
    assert!(matches!(
        integrity_fault(from_lines(&l)),
        IntegrityFault::SequenceGap {
            expected: 2,
            found: 3
        }
    ));
}

#[test]
fn reordered_records_are_detected() {
    let mut l = lines(&sample_journal());
    l.swap(2, 3);
    assert!(matches!(
        integrity_fault(from_lines(&l)),
        IntegrityFault::SequenceGap { .. }
    ));
}

#[test]
fn rehashed_forgery_breaks_the_chain_downstream() {
    // An attacker edits record 1 and recomputes its hash; record 2's prev_hash
    // no longer matches.
    let mut l = lines(&sample_journal());
    let mut env: serde_json::Value = serde_json::from_str(&l[1]).unwrap();
    env["body"]["prior_state"]["value"] = json!(42);
    let body = serde_json::to_string(&env["body"]).unwrap();
    let prev: [u8; 32] = hex::decode(env["prev"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    env["hash"] = json!(hex::encode(record_hash(&prev, 1, body.as_bytes())));
    l[1] = serde_json::to_string(&env).unwrap();
    assert_eq!(integrity_fault(from_lines(&l)), IntegrityFault::ChainBroken);
}

#[test]
fn garbage_in_the_middle_fails_closed() {
    let mut l = lines(&sample_journal());
    l.insert(2, "not json".into());
    assert_eq!(
        integrity_fault(from_lines(&l)),
        IntegrityFault::MalformedEnvelope
    );
}

#[test]
fn unknown_record_kind_fails_closed() {
    let storage = MemStorage::new();
    let body = r#"{"kind":"disable_defender"}"#;
    let hash = record_hash(&GENESIS_HASH, 0, body.as_bytes());
    let line = format!(
        "{{\"seq\":0,\"prev\":\"{}\",\"hash\":\"{}\",\"body\":{}}}\n",
        hex::encode(GENESIS_HASH),
        hex::encode(hash),
        body
    );
    storage.set_bytes(line.into_bytes());
    assert_eq!(integrity_fault(storage), IntegrityFault::MalformedBody);
}

#[test]
fn recovery_plan_reverts_everything_newest_first_after_crash() {
    let (mut j, _) = Journal::open(sample_journal()).unwrap();
    j.append(RecordBody::SessionStart {
        session_id: 1,
        at: 10,
    })
    .unwrap();
    j.append(begin(1, 1)).unwrap();
    j.append(RecordBody::TxnApplied { txn_id: 1, at: 11 })
        .unwrap();
    j.append(begin(2, 1)).unwrap(); // crash before apply
    let plan = RecoveryPlan::from_state(&j.state());
    assert_eq!(plan.crashed_session, Some(1));
    assert!(plan.enter_safe_mode);
    let order: Vec<TxnId> = plan.revert.iter().map(|t| t.begin.txn_id).collect();
    assert_eq!(order, vec![2, 1, 0]);
}

#[test]
fn clean_shutdown_needs_no_recovery() {
    let (j, _) = Journal::open(sample_journal()).unwrap();
    let plan = RecoveryPlan::from_state(&j.state());
    assert_eq!(plan.crashed_session, None);
    assert!(plan.revert.is_empty());
}

#[derive(Debug, Clone)]
enum Op {
    Begin,
    Apply(usize),
    Verify(usize, bool),
    Revert(usize),
    RevertFail(usize),
    Session,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        Just(Op::Begin),
        (0usize..8).prop_map(Op::Apply),
        (0usize..8, any::<bool>()).prop_map(|(i, b)| Op::Verify(i, b)),
        (0usize..8).prop_map(Op::Revert),
        (0usize..8).prop_map(Op::RevertFail),
        Just(Op::Session),
    ]
}

proptest! {
    /// Replaying the persisted journal always yields the same state as the live
    /// writer, and every applied-but-not-reverted txn is in the undo plan.
    #[test]
    fn replay_after_reopen_matches_live_state(ops in proptest::collection::vec(op(), 0..60)) {
        let (mut j, _) = Journal::open(MemStorage::new()).unwrap();
        let mut session: Option<u64> = None;
        let mut next_session = 0u64;
        let mut next_txn = 0u64;
        let mut live: Vec<u64> = Vec::new();
        for o in ops {
            match o {
                Op::Session => {
                    if let Some(s) = session.take() {
                        j.append(RecordBody::SessionEnd { session_id: s, at: 0 }).unwrap();
                    } else {
                        j.append(RecordBody::SessionStart { session_id: next_session, at: 0 }).unwrap();
                        session = Some(next_session);
                        next_session += 1;
                    }
                }
                Op::Begin => {
                    j.append(begin(next_txn, session.unwrap_or(0))).unwrap();
                    live.push(next_txn);
                    next_txn += 1;
                }
                Op::Apply(i) if !live.is_empty() => {
                    let t = live[i % live.len()];
                    j.append(RecordBody::TxnApplied { txn_id: t, at: 0 }).unwrap();
                }
                Op::Verify(i, ok) if !live.is_empty() => {
                    let t = live[i % live.len()];
                    j.append(RecordBody::TxnVerified { txn_id: t, ok, detail: String::new(), at: 0 }).unwrap();
                }
                Op::Revert(i) if !live.is_empty() => {
                    let t = live.remove(i % live.len());
                    j.append(RecordBody::TxnReverted { txn_id: t, reason: String::new(), at: 0 }).unwrap();
                }
                Op::RevertFail(i) if !live.is_empty() => {
                    let t = live[i % live.len()];
                    j.append(RecordBody::TxnRevertFailed { txn_id: t, error: "e".into(), at: 0 }).unwrap();
                }
                _ => {}
            }
        }
        let live_state = j.state();
        let (reopened, report) = Journal::open(j.into_storage()).unwrap();
        prop_assert_eq!(report.torn_tail_bytes_truncated, 0);
        prop_assert_eq!(&reopened.state(), &live_state);
        prop_assert!(live_state.orphan_record_seqs.is_empty());
        let mut active: Vec<u64> = live_state.active.keys().copied().collect();
        active.sort_unstable();
        let mut expected = live.clone();
        expected.sort_unstable();
        prop_assert_eq!(active, expected);
        let order: Vec<u64> = live_state.undo_order().iter().map(|t| t.begin.txn_id).collect();
        let mut sorted_desc = order.clone();
        sorted_desc.sort_unstable_by(|a, b| b.cmp(a));
        prop_assert_eq!(order, sorted_desc);
    }

    /// A torn write of any length is recovered: the journal reopens with all
    /// previously acknowledged records intact.
    #[test]
    fn any_torn_tail_recovers(cut in 0usize..400) {
        let storage = sample_journal();
        let acknowledged = storage.bytes();
        storage.inject(MemFault::TornWrite(cut));
        let (mut j, _) = Journal::open(storage).unwrap();
        let _ = j.append(begin(9, 0));
        let (j, _) = Journal::open(j.into_storage()).unwrap();
        // A full line that made it entirely (cut >= line length) is a durable
        // record; anything shorter is dropped.
        let bytes = j.into_storage().bytes();
        prop_assert!(bytes.starts_with(&acknowledged));
        prop_assert!(bytes.ends_with(b"\n"));
    }

    /// Flipping any single byte of a committed journal is detected, with one
    /// documented exception: altering the file's final newline makes the last
    /// record look like a torn tail. It is then either repaired (if still a
    /// valid record) or dropped, which equals deleting the last record, the
    /// limit a bare hash chain cannot detect (docs/UNVERIFIED.md U-JRN-3).
    /// Every earlier record always survives intact.
    #[test]
    fn single_byte_corruption_is_detected(pos in 0usize..10_000, xor in 1u8..=255) {
        let storage = sample_journal();
        let original = storage.bytes();
        let mut bytes = original.clone();
        let p = pos % bytes.len();
        bytes[p] ^= xor;
        storage.set_bytes(bytes);
        let result = Journal::open(storage);
        match result {
            Err(JournalError::Integrity { .. }) => {}
            Ok((j, report)) => {
                prop_assert_eq!(p, original.len() - 1, "only the final newline may be absorbed");
                if report.tail_newline_repaired {
                    prop_assert_eq!(j.records().len(), 5);
                } else {
                    prop_assert!(report.torn_tail_bytes_truncated > 0);
                    prop_assert_eq!(j.records().len(), 4);
                }
            }
            Err(e) => prop_assert!(false, "unexpected error {e}"),
        }
    }
}

/// Exhaustive version of `single_byte_corruption_is_detected`: every byte
/// position with every non-zero XOR. Slow in debug; run with
/// `cargo test --release -p torque-journal -- --ignored`.
#[test]
#[ignore = "exhaustive sweep, run explicitly in release mode"]
fn every_single_byte_corruption_is_detected_exhaustive() {
    let original = sample_journal().bytes();
    for p in 0..original.len() {
        for xor in 1u8..=255 {
            let mut bytes = original.clone();
            bytes[p] ^= xor;
            match Journal::open(MemStorage::from_bytes(bytes)) {
                Err(JournalError::Integrity { .. }) => {}
                Ok((j, report)) => {
                    assert_eq!(p, original.len() - 1, "undetected change at {p} xor {xor}");
                    let expected = if report.tail_newline_repaired { 5 } else { 4 };
                    assert_eq!(j.records().len(), expected);
                }
                Err(e) => panic!("unexpected error {e}"),
            }
        }
    }
}

#[test]
fn ledger_tracks_every_status_and_drops_undo_after_revert() {
    use torque_journal::ledger::{build_ledger, export_json, LedgerStatus};
    let (mut j, _) = Journal::open(sample_journal()).unwrap();
    j.append(begin(1, 1)).unwrap();
    j.append(RecordBody::TxnVerified {
        txn_id: 1,
        ok: false,
        detail: "differs".into(),
        at: 20,
    })
    .unwrap();
    j.append(RecordBody::TxnReverted {
        txn_id: 1,
        reason: "verify failed".into(),
        at: 21,
    })
    .unwrap();
    j.append(begin(2, 1)).unwrap();
    j.append(RecordBody::TxnRevertFailed {
        txn_id: 2,
        error: "locked".into(),
        at: 30,
    })
    .unwrap();
    j.append(begin(3, 1)).unwrap();
    let ledger = build_ledger(j.records());
    let status: Vec<_> = ledger.iter().map(|e| (e.txn_id, e.status)).collect();
    assert_eq!(
        status,
        vec![
            (0, LedgerStatus::Active),
            (1, LedgerStatus::Reverted),
            (2, LedgerStatus::RevertFailed),
            (3, LedgerStatus::Pending)
        ]
    );
    assert_eq!(ledger[0].why_key.as_deref(), Some("test.why"));
    assert_eq!(ledger[0].undo_token.as_deref(), Some("txn:0"));
    assert_eq!(ledger[1].undo_token, None);
    assert_eq!(ledger[2].status_detail.as_deref(), Some("locked"));
    let exported = export_json(&ledger).unwrap();
    assert!(exported.contains("torque-change-ledger-v1"));
}
