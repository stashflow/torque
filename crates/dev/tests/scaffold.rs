#![allow(clippy::unwrap_used)]

use std::path::Path;
use torque_dev::*;
use torque_feature::IssueKind;

fn scaffold(
    root: &Path,
    id: &str,
    tier: &str,
    risk: &str,
) -> Result<Vec<std::path::PathBuf>, String> {
    new_feature(&NewFeature {
        root,
        id,
        tier,
        risk,
    })
}

fn errors(root: &Path) -> Vec<String> {
    check(root)
        .unwrap()
        .into_iter()
        .filter(|i| i.severity == IssueKind::Error)
        .map(|i| i.message)
        .collect()
}

#[test]
fn scaffold_r1_then_check_reports_exactly_what_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let created = scaffold(tmp.path(), "stutter-hunter", "safe", "R1").unwrap();
    assert_eq!(created.len(), 6);
    let errs = errors(tmp.path());
    // Missing actuator, and the claims registry has not been regenerated.
    assert!(errs.iter().any(|e| e.starts_with("actuators:")), "{errs:?}");
    assert!(
        errs.iter().any(|e| e.contains("CLAIMS.md is out of date")),
        "{errs:?}"
    );
    write_claims(tmp.path()).unwrap();
    assert!(!errors(tmp.path()).iter().any(|e| e.contains("CLAIMS.md")));
    let claims = std::fs::read_to_string(tmp.path().join("docs/CLAIMS.md")).unwrap();
    assert!(claims.contains("| `stutter-hunter` | Safe | R1 | Draft | diagnostic_only |"));
}

#[test]
fn scaffold_r0_is_valid_apart_from_unknown_text() {
    let tmp = tempfile::tempdir().unwrap();
    scaffold(tmp.path(), "stutter-map", "safe", "R0").unwrap();
    write_claims(tmp.path()).unwrap();
    assert!(errors(tmp.path()).is_empty(), "{:?}", errors(tmp.path()));
    // But the manifest may not leave draft while UNKNOWN markers remain.
    let p = tmp.path().join("features/stutter-map/feature.yaml");
    let y = std::fs::read_to_string(&p)
        .unwrap()
        .replace("status: draft", "status: simulated");
    std::fs::write(&p, y).unwrap();
    write_claims(tmp.path()).unwrap();
    assert!(errors(tmp.path())
        .iter()
        .any(|e| e.contains("UNKNOWN markers remain")));
}

#[test]
fn scaffolder_refuses_forbidden_and_invalid_requests() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(scaffold(tmp.path(), "inject-me", "hook", "R3").is_err());
    assert!(scaffold(tmp.path(), "inject-me", "safe", "R3").is_err());
    assert!(scaffold(tmp.path(), "Bad_Id", "safe", "R1").is_err());
    assert!(scaffold(tmp.path(), "fine", "turbo", "R1").is_err());
    scaffold(tmp.path(), "fine", "safe", "R1").unwrap();
    assert!(scaffold(tmp.path(), "fine", "safe", "R1")
        .unwrap_err()
        .contains("refusing to overwrite"));
}

#[test]
fn check_flags_rule_packs_that_exceed_the_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    scaffold(tmp.path(), "display-doctor", "safe", "R0").unwrap();
    write_claims(tmp.path()).unwrap();
    std::fs::write(
        tmp.path().join("features/display-doctor/rules.json"),
        r#"{"schema_version":1,"pack_id":"display-doctor","pack_version":1,"rules":[{
            "id":"r1","feature_id":"display-doctor","condition":"a.b > 1",
            "finding":{"severity":"info","why_key":"k","evidence":["a.b"],"claims_allowed":["stutter_count_measured"]},
            "action":{"kind":"advise","advice_key":"k"}}]}"#,
    )
    .unwrap();
    assert!(errors(tmp.path())
        .iter()
        .any(|e| e.contains("does not allow")));
}

#[test]
fn repository_features_pass_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let errs = errors(&root);
    assert!(errs.is_empty(), "{errs:?}");
}

/// Compiles a generated probe stub against the real crates. Slow (builds a
/// fresh dependency tree), so run explicitly: `cargo test -p torque-dev -- --ignored`.
#[test]
#[ignore = "builds a temporary cargo project"]
fn generated_probe_stub_compiles() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(
        tmp.path().join("Cargo.toml"),
        format!(
            "[package]\nname = \"stubcheck\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[dependencies]\ntorque-feature = {{ path = {:?} }}\ntorque-rules = {{ path = {:?} }}\ntorque-capability = {{ path = {:?} }}\n[workspace]\n",
            repo.join("crates/feature"), repo.join("crates/rules"), repo.join("crates/capability")
        ),
    )
    .unwrap();
    std::fs::write(tmp.path().join("src/lib.rs"), probe_stub("stutter-hunter")).unwrap();
    let status = std::process::Command::new(env!("CARGO"))
        .args(["check", "--quiet", "--offline"])
        .env("CARGO_TARGET_DIR", repo.join("target/stubcheck"))
        .current_dir(tmp.path())
        .status()
        .unwrap();
    assert!(status.success());
}
