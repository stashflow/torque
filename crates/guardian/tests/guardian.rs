//! P8: crash-loop breaker and signed update manifests.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use ed25519_dalek::{Signer, SigningKey};
use torque_guardian::boot::{decide, BootDecision, BootGuard, BootRecord};
use torque_guardian::update::{
    bucket, parse_verified, plan, verify_staged, UpdateError, UpdateFile, UpdateManifest,
    UpdatePlan, UPDATE_DOMAIN,
};
use torque_signing::{domain, signed_message, SignatureEnvelope, TrustedKeys, SIGNATURE_FORMAT};

#[test]
fn breaker_trips_after_threshold_and_stays_safe() {
    let mut r = BootRecord::default();
    for _ in 0..3 {
        let (n, d) = decide(r, 3);
        assert_eq!(d, BootDecision::Start);
        r = n;
    }
    let (r, d) = decide(r, 3);
    assert_eq!(d, BootDecision::DisableAndRevert);
    assert_eq!(decide(r, 3).1, BootDecision::StaySafe);
}

#[test]
fn breaker_file_healthy_resets_and_corrupt_record_never_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("boot.json");
    let g = BootGuard::new(&p, 2);
    assert_eq!(g.on_start(), BootDecision::Start);
    g.mark_healthy();
    assert_eq!(g.on_start(), BootDecision::Start);
    assert_eq!(g.on_start(), BootDecision::Start);
    assert_eq!(g.on_start(), BootDecision::DisableAndRevert);
    g.mark_healthy(); // healthy after a trip does not silently re-enable
    assert_eq!(g.on_start(), BootDecision::StaySafe);
    g.user_reenable();
    assert_eq!(g.on_start(), BootDecision::Start);
    std::fs::write(&p, b"\xff garbage").unwrap();
    assert_eq!(g.on_start(), BootDecision::Start);
}

fn manifest(version: u64, files: Vec<UpdateFile>) -> UpdateManifest {
    UpdateManifest {
        format: "torque-update-v1".into(),
        manifest_version: version,
        product_version: "0.1.0".into(),
        files,
        rollout_percent: 100,
        paused: false,
        rollback: false,
    }
}

fn sign(dom: &[u8], payload: &[u8], sk: &SigningKey) -> SignatureEnvelope {
    let sig = sk.sign(&signed_message(dom, "root-test", payload));
    SignatureEnvelope {
        format: SIGNATURE_FORMAT.into(),
        algorithm: "ed25519".into(),
        key_id: "root-test".into(),
        signature_hex: hex::encode(sig.to_bytes()),
    }
}

fn keys(sk: &SigningKey) -> TrustedKeys {
    let mut k = TrustedKeys::new();
    k.add_hex("root-test", &hex::encode(sk.verifying_key().to_bytes()))
        .unwrap();
    k
}

#[test]
fn update_signature_domain_and_paths_are_enforced() {
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    let f = UpdateFile {
        path: "bin/torque-service".into(),
        sha256: "00".repeat(32),
        size: 1,
    };
    let payload = serde_json::to_vec(&manifest(2, vec![f.clone()])).unwrap();
    assert!(parse_verified(&payload, &sign(UPDATE_DOMAIN, &payload, &sk), &keys(&sk)).is_ok());
    // A kill-switch signature over the same bytes is not an update signature.
    assert!(matches!(
        parse_verified(
            &payload,
            &sign(domain::KILL_SWITCH, &payload, &sk),
            &keys(&sk)
        ),
        Err(UpdateError::Signature(_))
    ));
    for bad in ["../evil.exe", "/abs", "a\\b", ""] {
        let p = serde_json::to_vec(&manifest(
            2,
            vec![UpdateFile {
                path: bad.into(),
                ..f.clone()
            }],
        ))
        .unwrap();
        assert!(
            matches!(
                parse_verified(&p, &sign(UPDATE_DOMAIN, &p, &sk), &keys(&sk)),
                Err(UpdateError::Invalid(_))
            ),
            "{bad}"
        );
    }
}

#[test]
fn update_plan_is_monotonic_staged_pausable_and_rollbackable() {
    let m = manifest(
        5,
        vec![UpdateFile {
            path: "a".into(),
            sha256: "00".repeat(32),
            size: 0,
        }],
    );
    assert!(matches!(
        plan(m.clone(), 5, "dev"),
        Err(UpdateError::NotNewer { .. })
    ));
    assert!(matches!(
        plan(m.clone(), 4, "dev"),
        Ok(UpdatePlan::Install(_))
    ));
    assert_eq!(
        plan(
            UpdateManifest {
                paused: true,
                ..m.clone()
            },
            4,
            "dev"
        )
        .unwrap(),
        UpdatePlan::Skip("rollout paused")
    );
    assert_eq!(
        plan(
            UpdateManifest {
                rollout_percent: 0,
                ..m.clone()
            },
            4,
            "dev"
        )
        .unwrap(),
        UpdatePlan::Skip("not in this rollout stage")
    );
    assert!(matches!(
        plan(
            UpdateManifest {
                rollback: true,
                ..m.clone()
            },
            6,
            "dev"
        ),
        Ok(UpdatePlan::RollBack(_))
    ));
    // Buckets are stable and roughly uniform.
    assert_eq!(bucket("x"), bucket("x"));
    let under_half = (0..2000).filter(|i| bucket(&format!("d{i}")) < 50).count();
    assert!((900..1100).contains(&under_half), "{under_half}");
}

#[test]
fn staged_files_must_match_exactly() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("bin")).unwrap();
    std::fs::write(dir.path().join("bin/svc"), b"hello").unwrap();
    let good = UpdateFile {
        path: "bin/svc".into(),
        sha256: hex::encode(Sha256::digest(b"hello")),
        size: 5,
    };
    let m = manifest(2, vec![good.clone()]);
    verify_staged(dir.path(), &m).unwrap();
    std::fs::write(dir.path().join("extra.dll"), b"x").unwrap();
    assert!(verify_staged(dir.path(), &m).is_err());
    std::fs::remove_file(dir.path().join("extra.dll")).unwrap();
    let wrong = manifest(
        2,
        vec![UpdateFile {
            sha256: "ab".repeat(32),
            ..good
        }],
    );
    assert!(verify_staged(dir.path(), &wrong).is_err());
}
