//! P8: head anchoring closes the trailing-truncation gap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use torque_journal::anchor::{anchor_of, check_anchor, AnchorCheck, HeadAnchor};
use torque_journal::{Journal, MemStorage, RecordBody};

fn journal(n: usize) -> Journal<MemStorage> {
    let (mut j, _) = Journal::open(MemStorage::default()).unwrap();
    for _ in 0..n {
        j.append(RecordBody::SessionStart {
            session_id: 1,
            at: 0,
        })
        .unwrap();
    }
    j
}

#[test]
fn anchor_detects_trailing_truncation_and_divergence() {
    let j = journal(5);
    let a = anchor_of(j.records()).unwrap();
    assert_eq!(check_anchor(j.records(), Some(a)), AnchorCheck::Consistent);
    assert_eq!(check_anchor(j.records(), None), AnchorCheck::NoAnchor);
    // Attacker drops the last two records: the chain itself still verifies.
    let truncated = &j.records()[..3];
    assert!(matches!(
        check_anchor(truncated, Some(a)),
        AnchorCheck::Truncated { .. }
    ));
    let other = HeadAnchor { hash: [9; 32], ..a };
    assert_eq!(
        check_anchor(j.records(), Some(other)),
        AnchorCheck::Diverged { seq: a.seq }
    );
    // Crash between append and anchor write: journal runs past the anchor.
    let earlier = anchor_of(&j.records()[..4]).unwrap();
    assert_eq!(
        check_anchor(j.records(), Some(earlier)),
        AnchorCheck::Consistent
    );
    let s = serde_json::to_string(&a).unwrap();
    assert_eq!(serde_json::from_str::<HeadAnchor>(&s).unwrap(), a);
    assert!(serde_json::from_str::<HeadAnchor>(
        &s.to_uppercase()
            .replace("SEQ", "seq")
            .replace("HASH", "hash")
    )
    .is_err());
}
