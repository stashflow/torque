#![allow(clippy::unwrap_used)]

use serde_json::Value;
use std::path::PathBuf;
use torque_license::*;
use torque_signing::TrustedKeys;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/license/test-vector-1")
}

fn load<T: serde::de::DeserializeOwned>(name: &str) -> T {
    serde_json::from_slice(&std::fs::read(dir().join(name)).unwrap()).unwrap()
}

fn keys() -> (TrustedKeys, String) {
    let k: Value = load("test-key.json");
    let mut t = TrustedKeys::new();
    t.add_hex(
        k["key_id"].as_str().unwrap(),
        k["public_key_hex"].as_str().unwrap(),
    )
    .unwrap();
    (t, k["device_hash"].as_str().unwrap().to_owned())
}

#[test]
fn typescript_issued_token_validates_offline() {
    let (keys, device) = keys();
    let token: SignedBlob = load("token.json");
    let p = verify_token(&token, &keys, &device).unwrap();
    assert_eq!(p.license_id, "lic-0001");
    assert_eq!(p.max_activations, 3);
    assert_eq!(
        verify_token(&token, &keys, &"cd".repeat(32)),
        Err(LicenseError::WrongDevice)
    );
    let mut forged = token.clone();
    forged.payload_hex = hex::encode(
        String::from_utf8(hex::decode(&token.payload_hex).unwrap())
            .unwrap()
            .replace("\"max_activations\":3", "\"max_activations\":99"),
    );
    assert!(matches!(
        verify_token(&forged, &keys, &device),
        Err(LicenseError::Signature(_))
    ));
    // A license token is not a revocation list (domain separation).
    let mut rev = Revocations::default();
    assert!(rev.apply_signed(&token, &keys).is_err());
}

#[test]
fn revocation_lists_are_monotonic_and_revoke() {
    let (keys, device) = keys();
    let token: SignedBlob = load("token.json");
    let mut rev = Revocations::default();
    assert!(
        matches!(
            status(&token, &keys, &device, &rev),
            LicenseStatus::Licensed(_)
        ),
        "valid offline with no list at all"
    );
    rev.apply_signed(&load("revocations-v1.json"), &keys)
        .unwrap();
    assert!(matches!(
        status(&token, &keys, &device, &rev),
        LicenseStatus::Licensed(_)
    ));
    rev.apply_signed(&load("revocations-v2.json"), &keys)
        .unwrap();
    assert_eq!(status(&token, &keys, &device, &rev), LicenseStatus::Revoked);
    assert!(matches!(
        rev.apply_signed(&load("revocations-v1.json"), &keys),
        Err(LicenseError::NotNewer {
            offered: 1,
            current: 2
        })
    ));
    assert_eq!(
        status(&token, &keys, &device, &rev),
        LicenseStatus::Revoked,
        "rollback refused; still revoked"
    );
}

#[test]
fn device_hash_is_salted_and_order_sensitive() {
    let a = device_hash(b"salt", &["cpu:x", "board:y"]);
    assert_eq!(a.len(), 64);
    assert_ne!(a, device_hash(b"other", &["cpu:x", "board:y"]));
    assert_ne!(a, device_hash(b"salt", &["board:y", "cpu:x"]));
    assert_ne!(
        device_hash(b"salt", &["ab", "c"]),
        device_hash(b"salt", &["a", "bc"]),
        "separator prevents ambiguity"
    );
}
