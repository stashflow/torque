//! P9 acceptance: simulator traces with injected causes are attributed
//! correctly; exports carry no personal data; claims stay diagnostic.
#![allow(clippy::unwrap_used, clippy::float_cmp)]

use serde_json::json;
use torque_diagnostics::crash::*;
use torque_diagnostics::export::*;
use torque_diagnostics::regression::*;
use torque_diagnostics::side_panel::*;
use torque_diagnostics::stutter::*;
use torque_profiles::ProfilePack;
use torque_stats::BootstrapConfig;
use torque_telemetry::{FrameOrigin, FrameRecord};

fn frame(t: f64, ft: f64) -> FrameRecord {
    FrameRecord {
        process_name: "Game.exe".into(),
        process_id: 1,
        swap_chain: 1,
        runtime: "DXGI".into(),
        sync_interval: 0,
        present_flags: 0,
        present_mode: None,
        allows_tearing: None,
        origin: FrameOrigin::Untracked,
        cpu_start_ms: t,
        ms_between_presents: ft,
        ms_between_app_start: None,
        cpu_busy_ms: None,
        cpu_wait_ms: None,
        gpu_latency_ms: None,
        gpu_time_ms: None,
        gpu_busy_ms: None,
        gpu_wait_ms: None,
        ms_until_displayed: Some(ft),
        displayed: Some(true),
    }
}

/// 10 ms frames with spikes at chosen frame indices.
fn trace(spikes: &[(usize, f64)], n: usize) -> Vec<FrameRecord> {
    let mut t = 0.0;
    (0..n)
        .map(|i| {
            let ft = spikes
                .iter()
                .find(|(j, _)| *j == i)
                .map_or(10.0 + (i % 3) as f64 * 0.2, |(_, s)| *s);
            let f = frame(t, ft);
            t += ft;
            f
        })
        .collect()
}

fn sig(kind: SignalKind, s: f64, e: f64) -> Signal {
    Signal {
        kind,
        start_ms: s,
        end_ms: e,
        evidence: format!("probe:{kind:?}"),
    }
}

#[test]
fn injected_causes_are_attributed_and_unexplained_spikes_stay_unknown() {
    let frames = trace(&[(200, 80.0), (400, 60.0), (600, 120.0), (800, 50.0)], 1000);
    let events = detect(&frames, &StutterConfig::default());
    assert_eq!(events.len(), 4, "{events:?}");
    let at = |i: usize| frames[i].cpu_start_ms;
    let signals = vec![
        sig(SignalKind::ShaderCompile, at(200) - 5.0, at(200) + 40.0),
        sig(SignalKind::DiskStall, at(400) + 1.0, at(400) + 30.0),
        sig(SignalKind::VramOverBudget, at(600) - 500.0, at(600) + 500.0),
        // Distractors far from any spike.
        sig(SignalKind::BackgroundProcess, at(100), at(100) + 5.0),
        sig(SignalKind::Throttling, at(950), at(960)),
    ];
    let a = attribute(&events, &signals, 50.0);
    assert_eq!(a[0].causes[0].kind, SignalKind::ShaderCompile);
    assert_eq!(a[1].causes[0].kind, SignalKind::DiskStall);
    assert_eq!(a[2].causes[0].kind, SignalKind::VramOverBudget);
    assert!(
        a[3].causes.is_empty(),
        "no signal near the 4th spike: cause stays unknown, not guessed"
    );
    assert!(a.iter().all(|x| x
        .causes
        .iter()
        .all(|c| c.kind != SignalKind::BackgroundProcess && c.kind != SignalKind::Throttling)));
}

#[test]
fn steady_trace_has_no_stutters() {
    assert!(detect(&trace(&[], 1000), &StutterConfig::default()).is_empty());
    let generated_spike: Vec<FrameRecord> = trace(&[(300, 90.0)], 600)
        .into_iter()
        .enumerate()
        .map(|(i, mut f)| {
            f.origin = if i == 300 {
                FrameOrigin::Generated("AMD AFMF".into())
            } else {
                FrameOrigin::Application
            };
            f
        })
        .collect();
    assert!(
        detect(&generated_spike, &StutterConfig::default()).is_empty(),
        "generated frames are not stutters of the game"
    );
}

fn event_map() -> EventMap {
    let p = ProfilePack::parse(
        &std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../features/crash-coach/event-map.pack.json"
        ))
        .unwrap(),
    )
    .unwrap();
    EventMap::from_pack(&p).unwrap()
}

#[test]
fn crash_coach_and_stability_sentinel() {
    let m = event_map();
    assert!(!m.verified, "shipped table is unverified");
    let ev = |p: &str, id, at| EventRecord {
        provider: p.into(),
        event_id: id,
        at_unix_ms: at,
        image: None,
    };
    let events = vec![
        ev("Display", 4101, 100),
        ev("Display", 4101, 200),
        ev("Application Error", 1000, 150),
        ev("Microsoft-Windows-WHEA-Logger", 19, 120),
        ev("Microsoft-Windows-WHEA-Logger", 19, 130),
        ev("Microsoft-Windows-WHEA-Logger", 19, 140),
        ev("Some Provider", 7, 160),
        ev("Display", 4101, 5000),
    ];
    let f = crash_coach(&events, &m, 0, 1000);
    let get = |c| f.iter().find(|x| x.cause == c).unwrap();
    assert_eq!(
        get(CrashCause::DriverTimeout).count,
        2,
        "window excludes the late event"
    );
    assert_eq!(get(CrashCause::ApplicationCrash).count, 1);
    assert!(f.iter().all(|x| !x.mapping_verified));
    assert!(stability_sentinel(&f, 3).is_some());
    assert!(stability_sentinel(&f, 4).is_none());
}

#[test]
fn regression_radar_flags_only_real_regressions() {
    let u = UpdateEvent {
        what: "driver".into(),
        from_version: "1".into(),
        to_version: "2".into(),
    };
    let cfg = BootstrapConfig::default();
    let before = [120.0, 121.0, 119.5, 120.5, 120.2, 119.8];
    let worse = [110.0, 111.0, 109.5, 110.5, 110.2, 109.8];
    let same = [120.3, 119.9, 120.4, 120.1, 119.7, 120.6];
    assert_eq!(
        regression_radar(u.clone(), &before, &worse, 2.0, &cfg)
            .unwrap()
            .verdict,
        RegressionVerdict::Regression
    );
    assert_eq!(
        regression_radar(u.clone(), &before, &same, 2.0, &cfg)
            .unwrap()
            .verdict,
        RegressionVerdict::NoMeasurableChange
    );
    let r = regression_radar(u, &before, &worse, 2.0, &cfg).unwrap();
    assert!(
        !r.suggestions.is_empty(),
        "suggestions only; nothing automatic"
    );
}

#[test]
fn exports_contain_no_personal_data() {
    let raw = json!({
        "username": "alice",
        "machine_name": "ALICE-PC",
        "gpu": "AMD Radeon RX 9060 XT",
        "game_path": "C:\\Users\\alice\\Games\\thing.exe",
        "linux_path": "/home/alice/.cache/x",
        "note": "contact alice@example.com from 192.168.1.20 via 00:1A:2B:3C:4D:5E",
        "receipts": [{"metric": "avg_fps", "delta_pct": 4.1, "serial": "XYZ123"}]
    });
    let out = export(&raw).unwrap();
    for leaked in ["alice", "ALICE-PC", "192.168", "00:1A", "XYZ123"] {
        assert!(!out.contains(leaked), "{leaked} leaked: {out}");
    }
    assert!(
        out.contains("AMD Radeon RX 9060 XT"),
        "hardware class is kept"
    );
    assert!(out.contains("<user>"));
    assert!(check_clean(&serde_json::from_str(&out).unwrap()).is_empty());
}

#[test]
fn side_panel_keeps_the_worst_frame_per_bucket() {
    let frames = trace(&[(5, 70.0)], 50);
    let ev = downsample(&frames, 100.0, torque_api::Provenance::Simulated);
    assert!(!ev.is_empty());
    let worst = ev
        .iter()
        .map(|e| match e {
            torque_api::Event::TelemetryFrameSample {
                rendered_frame_time_ms,
                provenance,
                ..
            } => {
                assert_eq!(*provenance, torque_api::Provenance::Simulated);
                *rendered_frame_time_ms
            }
            _ => unreachable!(),
        })
        .fold(0.0, f64::max);
    assert_eq!(worst, 70.0);
    assert!(downsample(&frames, 0.0, torque_api::Provenance::Real).is_empty());
}
