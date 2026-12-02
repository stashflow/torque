//! P13 acceptance: a headless contract-test client drives the full flow in
//! the simulator with deterministic replay; schema compatibility; everything
//! labeled SIMULATED; the service works with no UI attached.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use torque_api::{Event, Notification, Provenance, Response};
use torque_service::timeline::Timeline;
use torque_service::{Session, SimApp};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rules() -> String {
    std::fs::read_to_string(repo().join("features/rig-doctor/rules.json")).unwrap()
}

struct Client {
    s: Session,
    next: u64,
    events: Vec<Event>,
}

impl Client {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params})
            .to_string();
        let out = self.s.handle_line(&line);
        let (resp, notes) = out.split_last().unwrap();
        for n in notes {
            let n: Notification = serde_json::from_str(n).unwrap();
            assert_eq!(n.method, "event");
            self.events.push(serde_json::from_value(n.params).unwrap());
        }
        let r: Response = serde_json::from_str(resp).unwrap();
        match (r.result, r.error) {
            (Some(v), None) => Ok(v),
            (None, Some(e)) => Err((e.code, e.message)),
            _ => panic!("exactly one of result/error"),
        }
    }
}

const TOKEN: &str = "test-token-0123456789abcdef";

fn client(sandbox: &Path) -> Client {
    let _ = std::fs::remove_dir_all(sandbox);
    std::fs::create_dir_all(sandbox).unwrap();
    Client {
        s: Session::new(SimApp::new(sandbox, &rules()).unwrap(), TOKEN),
        next: 0,
        events: vec![],
    }
}

fn full_flow(sandbox: &Path) -> (Timeline, Vec<Event>) {
    let mut c = client(sandbox);
    // Auth gate and version negotiation.
    assert_eq!(
        c.call("service.get_state", Value::Null).unwrap_err().0,
        -32002
    );
    assert_eq!(
        c.call(
            "session.hello",
            json!({"token": "wrong", "api_version": {"major": 1, "minor": 1}})
        )
        .unwrap_err()
        .0,
        -32002
    );
    assert_eq!(
        c.call(
            "session.hello",
            json!({"token": TOKEN, "api_version": {"major": 1, "minor": 9}})
        )
        .unwrap_err()
        .0,
        -32001
    );
    assert_eq!(
        c.call(
            "session.hello",
            json!({"token": TOKEN, "api_version": {"major": 2, "minor": 0}})
        )
        .unwrap_err()
        .0,
        -32001
    );
    assert_eq!(
        c.call(
            "session.hello",
            json!({"token": TOKEN, "api_version": {"major": 1, "minor": 0}})
        )
        .unwrap()["result"],
        "accepted"
    );
    c.call("events.subscribe", Value::Null).unwrap();
    assert_eq!(c.call("no.such.method", Value::Null).unwrap_err().0, -32601);

    // Scan -> findings -> apply -> verify -> revert.
    let scan = c.call("rig.scan", Value::Null).unwrap();
    let ids: BTreeSet<&str> = scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert!(
        ids.contains("rig.power.saver_on_ac") && ids.contains("rig.display.refresh_below_max"),
        "{ids:?}"
    );
    let props = scan["proposals"].as_array().unwrap();
    assert_eq!(props.len(), 2);
    let applied = c
        .call(
            "change.apply",
            json!({"proposal_id": props[0]["proposal_id"]}),
        )
        .unwrap();
    let tok = applied["undo_token"].as_str().unwrap().to_owned();
    assert_eq!(
        c.call("txn.revert", json!({"undo_token": tok})).unwrap()["restored"],
        true
    );
    c.call(
        "change.apply",
        json!({"proposal_id": props[1]["proposal_id"]}),
    )
    .unwrap();
    assert_eq!(
        c.call("change.apply", json!({"proposal_id": "prop-999"}))
            .unwrap_err()
            .0,
        -32602
    );

    // Experiment -> receipt.
    let exp = c
        .call(
            "experiment.run",
            json!({"simulated_effect": -0.06, "seed": 1}),
        )
        .unwrap();
    assert_eq!(exp["receipt"]["verdict"], "proven");
    assert!(exp["report"].as_str().unwrap().starts_with("SIMULATED"));

    // Clean Sweep: preview, quarantine, restore one, undo everything.
    let before: Vec<u8> = std::fs::read(sandbox.join("junk/crash.dmp")).unwrap();
    let pv = c.call("clean.preview", Value::Null).unwrap();
    let items: Vec<String> = pv["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(items.len(), 3);
    assert!(
        pv["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| !i["path"].as_str().unwrap().starts_with('/')),
        "paths are sandbox-relative"
    );
    let q = c.call("clean.quarantine", json!({"ids": items})).unwrap();
    assert!(!sandbox.join("junk/crash.dmp").exists());
    let first = q["undo_tokens"][0].as_str().unwrap().to_owned();
    c.call("txn.revert", json!({"undo_token": first})).unwrap();
    let undo = c.call("undo.everything", Value::Null).unwrap();
    assert_eq!(undo["failed"], json!([]));
    assert_eq!(
        std::fs::read(sandbox.join("junk/crash.dmp")).unwrap(),
        before,
        "byte-identical restore"
    );
    let ledger = c.call("ledger.list", Value::Null).unwrap();
    assert!(
        ledger
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["status"] == "reverted"),
        "{ledger}"
    );
    let st = c.call("service.get_state", Value::Null).unwrap();
    assert_eq!(st["active_txns"], 0);
    (c.s.timeline.clone(), c.events)
}

fn provenance(e: &Event) -> Option<Provenance> {
    match e {
        Event::ServiceState { provenance, .. }
        | Event::ScanProgress { provenance, .. }
        | Event::Actuator { provenance, .. }
        | Event::Experiment { provenance, .. }
        | Event::TelemetryFrameSample { provenance, .. }
        | Event::Clean { provenance, .. }
        | Event::LedgerEntry { provenance, .. } => Some(*provenance),
        Event::FindingCreated { finding } => Some(finding.provenance),
        Event::KillswitchNotice { .. } | Event::LicenseState { .. } => None,
    }
}

#[test]
fn full_flow_is_deterministic_replayable_schema_valid_and_simulated() {
    let sandbox =
        std::env::temp_dir().join(format!("torque-service-headless-{}", std::process::id()));
    let (t1, events) = full_flow(&sandbox);
    let (t2, _) = full_flow(&sandbox);
    assert_eq!(t1.to_jsonl(), t2.to_jsonl(), "deterministic replay");
    let replayed = Timeline::from_jsonl(&t1.to_jsonl()).unwrap();
    assert_eq!(replayed, t1);
    // Every outbound line is a schema-valid Response or event Notification.
    for line in replayed.outbound() {
        let v: Value = serde_json::from_str(line).unwrap();
        if v.get("method").is_some() {
            let n: Notification = serde_json::from_value(v).unwrap();
            let _: Event = serde_json::from_value(n.params).unwrap();
        } else {
            let _: Response = serde_json::from_value(v).unwrap();
        }
    }
    let kinds: BTreeSet<&'static str> = events
        .iter()
        .map(|e| match e {
            Event::ScanProgress { .. } => "scan",
            Event::FindingCreated { .. } => "finding",
            Event::Actuator { .. } => "actuator",
            Event::Experiment { .. } => "experiment",
            Event::Clean { .. } => "clean",
            Event::LedgerEntry { .. } => "ledger",
            Event::ServiceState { .. } => "state",
            _ => "other",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "actuator",
            "clean",
            "experiment",
            "finding",
            "ledger",
            "scan",
            "state"
        ]
        .into()
    );
    assert!(
        events
            .iter()
            .filter_map(provenance)
            .all(|p| p == Provenance::Simulated),
        "everything simulated is labeled"
    );
    // Scan progress is real (bound to checks) and never exceeds 1.
    for e in &events {
        if let Event::ScanProgress { progress, .. } = e {
            progress.validate().unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(&sandbox);
}

#[test]
fn every_emitted_or_shipped_text_key_is_localized_and_clean() {
    let strings: serde_json::Map<String, Value> =
        serde_json::from_slice(&std::fs::read(repo().join("resources/strings/en.json")).unwrap())
            .unwrap();
    let mut needed = BTreeSet::new();
    for entry in std::fs::read_dir(repo().join("features"))
        .unwrap()
        .flatten()
    {
        let p = entry.path().join("rules.json");
        if let Ok(b) = std::fs::read(&p) {
            let v: Value = serde_json::from_slice(&b).unwrap();
            for r in v["rules"].as_array().unwrap() {
                needed.insert(r["finding"]["why_key"].as_str().unwrap().to_owned());
                if let Some(k) = r["action"]
                    .get("advice_key")
                    .or_else(|| r["action"].get("why_key"))
                    .and_then(Value::as_str)
                {
                    needed.insert(k.to_owned());
                }
            }
        }
    }
    let sandbox = std::env::temp_dir().join(format!("torque-service-l10n-{}", std::process::id()));
    let (t, events) = full_flow(&sandbox);
    let _ = std::fs::remove_dir_all(&sandbox);
    for e in &events {
        match e {
            Event::LedgerEntry { what_key, .. } => needed.insert(what_key.clone()),
            Event::FindingCreated { finding } => needed.insert(finding.why_key.clone()),
            _ => false,
        };
    }
    for line in t.outbound() {
        if let Some(k) = serde_json::from_str::<Value>(line)
            .ok()
            .and_then(|v| v["result"]["note_key"].as_str().map(str::to_owned))
        {
            needed.insert(k);
        }
    }
    let missing: Vec<&String> = needed
        .iter()
        .filter(|k| !strings.contains_key(*k))
        .collect();
    assert!(missing.is_empty(), "missing strings: {missing:?}");
    // Draft copy obeys the claims screen (no boost/FPS wording, no scare counts).
    for (k, v) in &strings {
        torque_policy::claims::screen_copy(
            v.as_str().unwrap(),
            &[torque_policy::claims::Claim::DiagnosticOnly],
        )
        .unwrap_or_else(|e| panic!("{k}: {e:?}"));
    }
}

#[cfg(unix)]
#[test]
fn real_binary_over_a_unix_socket_requires_the_token() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    let dir = tempfile::tempdir().unwrap();
    let (sock, tok) = (dir.path().join("svc.sock"), dir.path().join("token"));
    let rules_path = repo().join("features/rig-doctor/rules.json");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_torque-service"))
        .args([
            "--simulator",
            "--socket",
            sock.to_str().unwrap(),
            "--token-file",
            tok.to_str().unwrap(),
            "--sandbox",
            dir.path().join("sb").to_str().unwrap(),
            "--rig-rules",
            rules_path.to_str().unwrap(),
        ])
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while !sock.exists() && start.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&tok).unwrap().permissions().mode() & 0o777,
        0o600,
        "token readable by owner only"
    );
    let token = std::fs::read_to_string(&tok).unwrap();
    let mut s = UnixStream::connect(&sock).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut line = String::new();
    writeln!(s, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "session.hello", "params": {"token": "nope", "api_version": {"major": 1, "minor": 1}}})).unwrap();
    r.read_line(&mut line).unwrap();
    assert!(line.contains("-32002"), "{line}");
    line.clear();
    writeln!(s, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "session.hello", "params": {"token": token, "api_version": {"major": 1, "minor": 1}}})).unwrap();
    r.read_line(&mut line).unwrap();
    assert!(line.contains("accepted"), "{line}");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn tripped_breaker_refuses_new_changes() {
    let dir = tempfile::tempdir().unwrap();
    let rules = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../features/rig-doctor/rules.json"
    ))
    .unwrap();
    let mut app = torque_service::SimApp::new(dir.path(), &rules).unwrap();
    app.trip_breaker().unwrap();
    assert!(app.breaker_tripped());
    let e = app
        .call(
            torque_api::Method::ChangeApply,
            &serde_json::json!({"proposal_id": "x"}),
        )
        .unwrap_err();
    assert_eq!(e.code, torque_api::ErrorCode::SafeModeActive);
    assert!(app
        .call(torque_api::Method::ServiceGetState, &serde_json::json!({}))
        .is_ok());
}
