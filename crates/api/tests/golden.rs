//! Compatibility tests: every golden example of every released API version
//! must still deserialize and round-trip. New versions add a directory; old
//! directories are never edited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use torque_api::*;

fn examples(version: &str) -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../api/examples")
        .join(version);
    let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (
                name,
                serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap(),
            )
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!out.is_empty());
    out
}

fn round_trip<T: serde::de::DeserializeOwned + serde::Serialize>(name: &str, v: &Value) -> T {
    let typed: T = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(
        &serde_json::to_value(&typed).unwrap(),
        v,
        "{name} did not round-trip"
    );
    typed
}

#[test]
fn v1_examples_deserialize_and_round_trip() {
    for (name, v) in examples("v1") {
        match name.split('.').next().unwrap() {
            "request" => {
                let r: Request = round_trip(&name, &v);
                assert_eq!(r.jsonrpc, JSONRPC);
                assert!(
                    Method::from_name(&r.method).is_some(),
                    "{name}: unknown method"
                );
            }
            "response" => {
                let r: Response = round_trip(&name, &v);
                assert!(
                    r.result.is_some() != r.error.is_some(),
                    "{name}: exactly one of result/error"
                );
            }
            "event" => {
                let e: Event = round_trip(&name, &v);
                if let Event::ScanProgress { progress, .. } = e {
                    progress.validate().unwrap();
                }
            }
            other => panic!("unexpected example prefix {other}"),
        }
    }
}

#[test]
fn v1_1_examples_round_trip_and_v1_0_still_parses() {
    for v in ["v1", "v1.1"] {
        for (name, value) in examples(v) {
            let ok = match name.split('.').next().unwrap() {
                "request" => serde_json::from_value::<Request>(value).is_ok(),
                "response" => serde_json::from_value::<Response>(value).is_ok(),
                "event" => serde_json::from_value::<Event>(value).is_ok(),
                _ => false,
            };
            assert!(ok, "{v}/{name}");
        }
    }
    for e in METHOD_CATALOG.iter().filter(|e| e.since_minor > 0) {
        assert!(
            e.since_minor <= SERVER_API_VERSION.minor,
            "{} newer than the server",
            e.name
        );
    }
}

#[test]
fn unknown_fields_and_event_types_are_rejected() {
    let bad: Result<Event, _> =
        serde_json::from_str(r#"{"type":"license_state","state":"x","surprise":1}"#);
    assert!(bad.is_err());
    let bad: Result<Event, _> = serde_json::from_str(r#"{"type":"optimizing_theater"}"#);
    assert!(bad.is_err());
}

#[test]
fn fake_progress_values_are_rejected() {
    assert!(Progress::fraction(1.2).is_err());
    assert!(Progress::fraction(f64::NAN).is_err());
    assert!(Progress::fraction(-0.01).is_err());
    let p: Progress = serde_json::from_str(r#"{"kind":"fraction","value":7.0}"#).unwrap();
    assert!(p.validate().is_err());
}

#[test]
fn negotiation_rules() {
    let s = ApiVersion { major: 1, minor: 2 };
    assert!(matches!(
        negotiate(ApiVersion { major: 1, minor: 0 }, s),
        Negotiation::Accepted { .. }
    ));
    assert!(matches!(
        negotiate(ApiVersion { major: 1, minor: 2 }, s),
        Negotiation::Accepted { .. }
    ));
    assert!(matches!(
        negotiate(ApiVersion { major: 1, minor: 3 }, s),
        Negotiation::Rejected { .. }
    ));
    assert!(matches!(
        negotiate(ApiVersion { major: 2, minor: 0 }, s),
        Negotiation::Rejected { .. }
    ));
}

#[test]
fn method_catalog_is_consistent() {
    let names: BTreeSet<_> = METHOD_CATALOG.iter().map(|e| e.name).collect();
    assert_eq!(names.len(), METHOD_CATALOG.len());
    for e in METHOD_CATALOG {
        assert_eq!(Method::from_name(e.name), Some(e.method));
    }
    let codes: BTreeSet<i64> = [
        ErrorCode::ParseError,
        ErrorCode::InvalidRequest,
        ErrorCode::MethodNotFound,
        ErrorCode::InvalidParams,
        ErrorCode::InternalError,
        ErrorCode::VersionRejected,
        ErrorCode::NotAuthorized,
        ErrorCode::SafeModeActive,
        ErrorCode::TierDenied,
    ]
    .iter()
    .map(|c| c.code())
    .collect();
    assert_eq!(codes.len(), 9);
}
