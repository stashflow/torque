//! UI copy gates: every desktop string passes the policy copy screen with the
//! claims its screen may make, and every key the UI looks up exists.
use std::collections::BTreeMap;
use std::path::PathBuf;
use torque_policy::claims::{screen_copy, Claim};

fn ui() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ui")
}

fn copy() -> BTreeMap<String, String> {
    serde_json::from_str(&std::fs::read_to_string(ui().join("copy.en.json")).unwrap()).unwrap()
}

fn product() -> BTreeMap<String, String> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../resources/strings/en.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// Proof shows measured receipts (rendered FPS and lows, definition labeled);
/// every other screen is diagnostic only.
fn claims_for(key: &str) -> &'static [Claim] {
    if key.starts_with("proof.") {
        &[Claim::RenderedFpsMeasured, Claim::LowsMeasured]
    } else {
        &[Claim::DiagnosticOnly]
    }
}

#[test]
fn every_ui_string_passes_the_copy_screen() {
    let bad: Vec<String> = copy()
        .iter()
        .filter_map(|(k, v)| screen_copy(v, claims_for(k)).err().map(|e| format!("{k}: {e:?} in {v:?}")))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn every_literal_key_the_ui_uses_exists() {
    let copy = copy();
    let product = product();
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(ui().join("js")).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        // Literal lookups only: t("key") and t("key", ...). Template keys
        // (`rig.severity.${x}`) are covered at runtime by the smoke test.
        for (at, _) in src.match_indices("t(\"") {
            // `t` must be a standalone identifier (not toast(, split(, ...).
            let prev = src[..at].chars().next_back();
            if prev.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$') {
                continue;
            }
            let rest = &src[at + 3..];
            let Some(end) = rest.find('"') else { continue };
            let key = &rest[..end];
            if !copy.contains_key(key) && !product.contains_key(key) {
                missing.push(format!("{}: {key}", path.file_name().unwrap().to_string_lossy()));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn static_boot_text_matches_the_copy_file() {
    let html = std::fs::read_to_string(ui().join("index.html")).unwrap();
    assert!(html.contains(&copy()["app.connecting"]));
}

/// The CSP is `style-src 'self'; script-src 'self'`, which silently drops
/// inline style attributes and inline handlers. Keep them out of the UI.
#[test]
fn ui_has_no_inline_styles_or_handlers() {
    let mut hits = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(ui().join("js")).unwrap().map(|e| e.unwrap().path()).collect();
    files.push(ui().join("index.html"));
    for path in files {
        let src = std::fs::read_to_string(&path).unwrap();
        for needle in ["style=\"", "style='", " onclick=", " onload=", " onerror=", " oninput=", " onchange="] {
            if src.contains(needle) {
                hits.push(format!("{}: {needle}", path.file_name().unwrap().to_string_lossy()));
            }
        }
    }
    assert!(hits.is_empty(), "{hits:#?}");
}
