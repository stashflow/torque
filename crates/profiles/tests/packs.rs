#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use torque_profiles::*;

fn vector_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/profile-pack/test-vector-1")
}

struct Vector {
    payload: Vec<u8>,
    envelope: SignatureEnvelope,
    key_id: String,
    seed: [u8; 32],
    public_hex: String,
}

fn vector() -> Vector {
    let d = vector_dir();
    let key: Value =
        serde_json::from_slice(&std::fs::read(d.join("test-key.json")).unwrap()).unwrap();
    Vector {
        payload: std::fs::read(d.join("pack.json")).unwrap(),
        envelope: serde_json::from_slice(&std::fs::read(d.join("pack.sig.json")).unwrap()).unwrap(),
        key_id: key["key_id"].as_str().unwrap().to_owned(),
        seed: hex::decode(key["seed_hex"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap(),
        public_hex: key["public_key_hex"].as_str().unwrap().to_owned(),
    }
}

fn trusted(v: &Vector) -> TrustedKeys {
    let mut k = TrustedKeys::new();
    k.add_hex(&v.key_id, &v.public_hex).unwrap();
    k
}

fn sign(payload: &[u8], key_id: &str, seed: &[u8; 32]) -> SignatureEnvelope {
    let sk = SigningKey::from_bytes(seed);
    SignatureEnvelope {
        format: SIGNATURE_FORMAT.into(),
        algorithm: "ed25519".into(),
        key_id: key_id.into(),
        signature_hex: hex::encode(sk.sign(&signed_message(key_id, payload)).to_bytes()),
    }
}

#[test]
fn typescript_signed_vector_verifies_in_rust() {
    let v = vector();
    let vp = verify_and_parse(&v.payload, &v.envelope, &trusted(&v)).unwrap();
    assert_eq!(vp.pack.pack_id, "test.example-pack");
    assert_eq!(vp.pack.entries.len(), 2);
}

#[test]
fn rust_and_typescript_produce_identical_signatures() {
    let v = vector();
    let sk = SigningKey::from_bytes(&v.seed);
    assert_eq!(hex::encode(sk.verifying_key().to_bytes()), v.public_hex);
    assert_eq!(sign(&v.payload, &v.key_id, &v.seed), v.envelope);
}

#[test]
fn bad_signatures_are_rejected_before_parsing() {
    let v = vector();
    let keys = trusted(&v);
    let mut tampered = v.payload.clone();
    let n = tampered.len();
    tampered[n - 3] ^= 1;
    assert_eq!(
        verify_and_parse(&tampered, &v.envelope, &keys),
        Err(SignatureError::Signature(
            torque_signing::SignatureError::Invalid
        ))
    );

    let mut env = v.envelope.clone();
    env.signature_hex.replace_range(
        0..2,
        if &env.signature_hex[0..2] == "00" {
            "01"
        } else {
            "00"
        },
    );
    assert_eq!(
        verify_and_parse(&v.payload, &env, &keys),
        Err(SignatureError::Signature(
            torque_signing::SignatureError::Invalid
        ))
    );

    let garbage = b"this is not json";
    let env = sign(garbage, &v.key_id, &[9u8; 32]);
    assert_eq!(
        verify_and_parse(garbage, &env, &keys),
        Err(SignatureError::Signature(
            torque_signing::SignatureError::Invalid
        ))
    );

    let env = SignatureEnvelope {
        key_id: "unknown".into(),
        ..v.envelope.clone()
    };
    assert!(matches!(
        verify_and_parse(&v.payload, &env, &keys),
        Err(SignatureError::Signature(
            torque_signing::SignatureError::UnknownKey(_)
        ))
    ));
    let env = SignatureEnvelope {
        algorithm: "rsa".into(),
        ..v.envelope.clone()
    };
    assert!(matches!(
        verify_and_parse(&v.payload, &env, &keys),
        Err(SignatureError::Signature(
            torque_signing::SignatureError::Algorithm(_)
        ))
    ));
    let env = SignatureEnvelope {
        signature_hex: "abc".into(),
        ..v.envelope.clone()
    };
    assert_eq!(
        verify_and_parse(&v.payload, &env, &keys),
        Err(SignatureError::Signature(
            torque_signing::SignatureError::Encoding
        ))
    );
}

#[test]
fn signed_but_invalid_pack_is_rejected() {
    let v = vector();
    let payload = br#"{"schema_version":1,"pack_id":"x","pack_version":1,"description":"","entries":[],"extra":1}"#;
    let env = sign(payload, &v.key_id, &v.seed);
    assert!(matches!(
        verify_and_parse(payload, &env, &trusted(&v)),
        Err(SignatureError::Pack(_))
    ));
}

fn entry(key: &str, value: Value, applies: Value) -> Value {
    json!({
        "key": key,
        "value": value,
        "provenance": {"source": {"kind": "owner_supplied", "artifact": "a.ini"}, "recorded_by": "owner", "recorded_on": "2026-12-01"},
        "applies_to": applies
    })
}

fn pack_json(version: u64, entries: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema_version": 1, "pack_id": "games.example", "pack_version": version,
        "description": "test", "entries": entries
    }))
    .unwrap()
}

const ANY: &str = r#"{"title":null,"game_build":null,"driver":null,"os_build":null}"#;

#[test]
fn unset_cannot_carry_a_value_and_verified_assumptions_are_refused() {
    let any: Value = serde_json::from_str(ANY).unwrap();
    let bad = pack_json(
        1,
        vec![entry(
            "k",
            json!({"status": "unset", "missing": "m", "value": 0}),
            any.clone(),
        )],
    );
    assert!(ProfilePack::parse(&bad).is_err());
    let bad = pack_json(
        1,
        vec![entry("k", json!({"status": "verified"}), any.clone())],
    );
    assert!(ProfilePack::parse(&bad).is_err());
    let mut e = entry("k", json!({"status": "verified", "value": 1}), any);
    e["provenance"]["source"] = json!({"kind": "assumption", "rationale": "guess"});
    assert!(ProfilePack::parse(&pack_json(1, vec![e])).is_err());
}

#[test]
fn schema_version_ids_and_ranges_are_validated() {
    let any: Value = serde_json::from_str(ANY).unwrap();
    let mut p: Value = serde_json::from_slice(&pack_json(1, vec![])).unwrap();
    p["schema_version"] = json!(2);
    assert!(matches!(
        ProfilePack::parse(&serde_json::to_vec(&p).unwrap()),
        Err(PackError::SchemaVersion { .. })
    ));
    assert!(ProfilePack::parse(&pack_json(
        1,
        vec![entry(
            "bad key!",
            json!({"status":"unset","missing":"m"}),
            any.clone()
        )]
    ))
    .is_err());
    let empty_range = json!({"title": null, "game_build": {"min_inclusive": "2.0", "max_exclusive": "1.0"}, "driver": null, "os_build": null});
    assert!(matches!(
        ProfilePack::parse(&pack_json(
            1,
            vec![entry(
                "k",
                json!({"status":"unset","missing":"m"}),
                empty_range
            )]
        )),
        Err(PackError::BadRange { .. })
    ));
    let dup = vec![
        entry("k", json!({"status":"unset","missing":"m"}), any.clone()),
        entry("k", json!({"status":"unverified","value":1}), any),
    ];
    assert!(matches!(
        ProfilePack::parse(&pack_json(1, dup)),
        Err(PackError::DuplicateKey(_))
    ));
}

#[test]
fn lookup_respects_build_ranges_and_fails_closed_on_unknown_versions() {
    let r1 = json!({"title": "g", "game_build": {"min_inclusive": "1.0", "max_exclusive": "2.0"}, "driver": null, "os_build": null});
    let r2 = json!({"title": "g", "game_build": {"min_inclusive": "2.0", "max_exclusive": null}, "driver": null, "os_build": null});
    let pack = ProfilePack::parse(&pack_json(
        1,
        vec![
            entry(
                "cfg.path",
                json!({"status": "verified", "value": "old"}),
                r1,
            ),
            entry(
                "cfg.path",
                json!({"status": "unset", "missing": "not yet captured for 2.x"}),
                r2,
            ),
        ],
    ))
    .unwrap();
    let ctx = |b: Option<&str>| BuildContext {
        title: Some("g".into()),
        game_build: b.map(|s| DottedVersion::parse(s).unwrap()),
        ..BuildContext::default()
    };
    assert!(
        matches!(pack.lookup("cfg.path", &ctx(Some("1.5"))), Lookup::Verified(v, _) if v == "old")
    );
    assert!(matches!(
        pack.lookup("cfg.path", &ctx(Some("2.1"))),
        Lookup::Unset { .. }
    ));
    assert_eq!(
        pack.lookup("cfg.path", &ctx(Some("0.9"))),
        Lookup::NotApplicable
    );
    assert_eq!(pack.lookup("cfg.path", &ctx(None)), Lookup::NotApplicable);
    assert_eq!(
        pack.lookup("missing.key", &ctx(Some("1.5"))),
        Lookup::NotApplicable
    );
    let other_title = BuildContext {
        title: Some("h".into()),
        ..ctx(Some("1.5"))
    };
    assert_eq!(pack.lookup("cfg.path", &other_title), Lookup::NotApplicable);
}

#[test]
fn overlapping_entries_are_ambiguous_not_guessed() {
    let wide = json!({"title": null, "game_build": null, "driver": null, "os_build": {"min_inclusive": "10", "max_exclusive": null}});
    let any: Value = serde_json::from_str(ANY).unwrap();
    let pack = ProfilePack::parse(&pack_json(
        1,
        vec![
            entry("t", json!({"status": "verified", "value": 1}), any),
            entry("t", json!({"status": "verified", "value": 2}), wide),
        ],
    ))
    .unwrap();
    let ctx = BuildContext {
        os_build: Some(DottedVersion::parse("10.0.26100").unwrap()),
        ..BuildContext::default()
    };
    assert_eq!(pack.lookup("t", &ctx), Lookup::NotApplicable);
}

fn verified(version: u64, seed: u8) -> VerifiedPack {
    let v = vector();
    let any: Value = serde_json::from_str(ANY).unwrap();
    let payload = pack_json(
        version,
        vec![entry(
            "k",
            json!({"status": "unverified", "value": seed}),
            any,
        )],
    );
    let env = sign(&payload, &v.key_id, &v.seed);
    verify_and_parse(&payload, &env, &trusted(&v)).unwrap()
}

#[test]
fn store_enforces_monotonic_versions_and_allows_local_rollback() {
    let mut store = PackStore::new();
    assert_eq!(
        store.install(verified(1, 0)).unwrap(),
        InstallOutcome::Installed { version: 1 }
    );
    assert_eq!(
        store.install(verified(1, 0)).unwrap(),
        InstallOutcome::AlreadyInstalled { version: 1 }
    );
    assert!(matches!(
        store.install(verified(1, 7)),
        Err(StoreError::ConflictingContent { .. })
    ));
    assert_eq!(
        store.install(verified(3, 0)).unwrap(),
        InstallOutcome::Installed { version: 3 }
    );
    assert!(matches!(
        store.install(verified(2, 0)),
        Err(StoreError::NotNewer {
            offered: 2,
            installed: 3,
            ..
        })
    ));
    assert_eq!(store.rollback("games.example").unwrap(), 1);
    assert_eq!(store.active("games.example").unwrap().pack.pack_version, 1);
    // A local rollback never re-opens the door to an older remote version.
    assert!(matches!(
        store.install(verified(2, 0)),
        Err(StoreError::NotNewer { .. })
    ));
    assert_eq!(store.high_water_mark("games.example"), Some(3));
    assert!(matches!(
        store.rollback("games.example"),
        Err(StoreError::NothingToRollBack(_))
    ));
    assert!(matches!(
        store.rollback("nope"),
        Err(StoreError::UnknownPack(_))
    ));
}

#[test]
fn dotted_version_known_answers() {
    let v = |s| DottedVersion::parse(s).unwrap();
    assert!(v("10.0.26100") > v("10.0.22631"));
    assert_eq!(v("1.2"), v("1.2.0"));
    assert!(v("1.10") > v("1.9"));
    for bad in ["", "1..2", "1.a", "-1", "1.2.", " 1", "1.2.3.4.5.6.7.8.9"] {
        assert!(DottedVersion::parse(bad).is_err(), "{bad:?}");
    }
}

proptest! {
    #[test]
    fn version_ordering_matches_tuple_ordering(a in proptest::collection::vec(0u64..1000, 1..5),
                                                b in proptest::collection::vec(0u64..1000, 1..5)) {
        let fmt = |v: &[u64]| v.iter().map(u64::to_string).collect::<Vec<_>>().join(".");
        let pad = |v: &[u64]| { let mut x = v.to_vec(); x.resize(5, 0); x };
        let (va, vb) = (DottedVersion::parse(&fmt(&a)).unwrap(), DottedVersion::parse(&fmt(&b)).unwrap());
        prop_assert_eq!(va.cmp(&vb), pad(&a).cmp(&pad(&b)));
        // Display round-trips through parse.
        prop_assert_eq!(DottedVersion::parse(&va.to_string()).unwrap(), va);
    }

    #[test]
    fn arbitrary_payloads_never_verify_with_the_vector_signature(payload in proptest::collection::vec(any::<u8>(), 0..512)) {
        let v = vector();
        prop_assume!(payload != v.payload);
        prop_assert!(verify_and_parse(&payload, &v.envelope, &trusted(&v)).is_err());
    }
}
