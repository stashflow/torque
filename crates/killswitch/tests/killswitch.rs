#![allow(clippy::unwrap_used)]

use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;
use serde_json::json;
use torque_killswitch::*;
use torque_signing::{domain, signed_message, SignatureEnvelope, TrustedKeys, SIGNATURE_FORMAT};

const SEED: [u8; 32] = [7u8; 32];

fn keys() -> TrustedKeys {
    let mut k = TrustedKeys::new();
    k.add_hex(
        "ks-test",
        &hex::encode(SigningKey::from_bytes(&SEED).verifying_key().to_bytes()),
    )
    .unwrap();
    k
}

fn sign(domain: &[u8], payload: &[u8]) -> SignatureEnvelope {
    SignatureEnvelope {
        format: SIGNATURE_FORMAT.into(),
        algorithm: "ed25519".into(),
        key_id: "ks-test".into(),
        signature_hex: hex::encode(
            SigningKey::from_bytes(&SEED)
                .sign(&signed_message(domain, "ks-test", payload))
                .to_bytes(),
        ),
    }
}

fn manifest(version: u64, features: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema_version": 1, "manifest_version": version, "issued_on": "2026-12-01", "features": features
    }))
    .unwrap()
}

#[test]
fn no_manifest_means_nothing_is_killed() {
    assert_eq!(KillSwitch::new().state("queue-zero"), KillState::Enabled);
}

#[test]
fn pause_revert_and_restore_transitions() {
    let mut ks = KillSwitch::new();
    let m1 = manifest(
        1,
        json!({"queue-zero": {"state": "paused_and_reverted", "message_key": "ks.qz"}}),
    );
    let t = ks
        .apply_signed(&m1, &sign(domain::KILL_SWITCH, &m1), &keys())
        .unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].to, KillState::PausedAndReverted);
    assert_eq!(ks.state("queue-zero"), KillState::PausedAndReverted);

    // Omitting a feature in a newer manifest re-enables it.
    let m2 = manifest(2, json!({}));
    let t = ks
        .apply_signed(&m2, &sign(domain::KILL_SWITCH, &m2), &keys())
        .unwrap();
    assert_eq!(t[0].from, KillState::PausedAndReverted);
    assert_eq!(t[0].to, KillState::Enabled);
}

#[test]
fn replayed_or_older_manifests_are_rejected_and_state_is_kept() {
    let mut ks = KillSwitch::new();
    let m5 = manifest(
        5,
        json!({"stutter-map": {"state": "paused", "message_key": "k"}}),
    );
    ks.apply_signed(&m5, &sign(domain::KILL_SWITCH, &m5), &keys())
        .unwrap();
    for v in [5, 4, 0] {
        let m = manifest(v, json!({}));
        assert!(matches!(
            ks.apply_signed(&m, &sign(domain::KILL_SWITCH, &m), &keys()),
            Err(KillSwitchError::NotNewer { .. })
        ));
    }
    assert_eq!(ks.state("stutter-map"), KillState::Paused);
}

#[test]
fn a_profile_pack_signature_cannot_be_replayed_as_a_kill_switch() {
    let m = manifest(1, json!({}));
    let mut ks = KillSwitch::new();
    for d in [domain::PROFILE_PACK, domain::RULE_PACK] {
        assert!(matches!(
            ks.apply_signed(&m, &sign(d, &m), &keys()),
            Err(KillSwitchError::Signature(
                torque_signing::SignatureError::Invalid
            ))
        ));
    }
    assert_eq!(ks.accepted_version(), None);
}

#[test]
fn malformed_manifests_are_rejected_after_signature_check() {
    let mut ks = KillSwitch::new();
    for payload in [
        manifest(
            1,
            json!({"Bad ID": {"state": "paused", "message_key": "k"}}),
        ),
        manifest(
            1,
            json!({"x": {"state": "enable_everything", "message_key": "k"}}),
        ),
        br#"{"schema_version":2,"manifest_version":1,"issued_on":"","features":{}}"#.to_vec(),
        br#"{"schema_version":1,"manifest_version":1,"issued_on":"","features":{},"run":"cmd"}"#
            .to_vec(),
    ] {
        assert!(ks
            .apply_signed(&payload, &sign(domain::KILL_SWITCH, &payload), &keys())
            .is_err());
    }
}

proptest! {
    #[test]
    fn random_payloads_with_a_valid_signature_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        let mut ks = KillSwitch::new();
        let _ = ks.apply_signed(&bytes, &sign(domain::KILL_SWITCH, &bytes), &keys());
    }
}
