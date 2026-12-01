//! P1 acceptance: Bottleneck Radar labels synthetic simulator traces
//! correctly; calibration and replay fixtures behave as specified.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;
use std::path::PathBuf;
use torque_hwsim::synth::*;
use torque_profiles::{BuildContext, ProfilePack};
use torque_radar::calibration::*;
use torque_radar::*;
use torque_telemetry::recording::Recording;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sim_thresholds() -> (RadarThresholds, ThresholdStatus) {
    let pack = ProfilePack::parse(
        &std::fs::read(repo().join("fixtures/profile-pack/radar-sim/pack.json")).unwrap(),
    )
    .unwrap();
    RadarThresholds::from_pack(&pack, &BuildContext::default()).unwrap()
}

fn run(rec: &Recording) -> RadarResult {
    let (t, s) = sim_thresholds();
    classify(
        &RadarInput {
            frames: &rec.frames,
            vram: rec.header.target_vram,
        },
        &t,
        s,
    )
}

fn expected(kind: SceneKind) -> Bottleneck {
    Bottleneck::parse(kind.label()).unwrap()
}

#[test]
fn every_synthetic_kind_is_labeled_correctly_across_seeds() {
    for kind in SceneKind::ALL {
        for seed in 0..50 {
            let rec = synth_trace(
                kind,
                SynthOptions {
                    seed,
                    ..SynthOptions::default()
                },
            );
            let r = run(&rec);
            assert_eq!(r.label, expected(kind), "{kind:?} seed {seed}: {r:#?}");
            assert_eq!(
                r.thresholds,
                ThresholdStatus::Unverified,
                "placeholders are never verified"
            );
            assert!(!r.reasons.is_empty());
            if matches!(
                kind,
                SceneKind::GpuBound | SceneKind::CpuBound | SceneKind::FrameLimited
            ) {
                assert!(
                    r.confidence >= 0.9,
                    "{kind:?} seed {seed}: confidence {}",
                    r.confidence
                );
            }
        }
    }
}

#[test]
fn generated_frames_are_excluded_from_classification() {
    let rec = synth_trace(
        SceneKind::GpuBound,
        SynthOptions {
            interleave_generated: true,
            ..SynthOptions::default()
        },
    );
    let r = run(&rec);
    assert_eq!(r.label, Bottleneck::GpuBound);
    assert!(r.rendered_frames_only);
    assert_eq!(r.features.unwrap().frames_used, 600);
}

#[test]
fn vram_bound_needs_a_vram_source_and_says_so() {
    let mut rec = synth_trace(SceneKind::VramBound, SynthOptions::default());
    rec.header.target_vram = None;
    let r = run(&rec);
    assert_ne!(r.label, Bottleneck::VramBound);
    assert!(r.not_evaluated.iter().any(|n| n.starts_with("vram")));
}

#[test]
fn fails_closed_on_thin_or_missing_data() {
    let short = synth_trace(
        SceneKind::GpuBound,
        SynthOptions {
            frames: 50,
            ..SynthOptions::default()
        },
    );
    assert_eq!(run(&short).label, Bottleneck::Undetermined);
    // PresentMon --no_track_gpu: no GPU busy at all.
    let blind = synth_trace(
        SceneKind::GpuBound,
        SynthOptions {
            missing_gpu_fraction: 1.0,
            ..SynthOptions::default()
        },
    );
    let r = run(&blind);
    assert_eq!(r.label, Bottleneck::Undetermined);
    assert!(r.reasons[0].contains("busy known"));
}

#[test]
fn unset_or_invalid_thresholds_are_refused() {
    let mut pack: serde_json::Value = serde_json::from_slice(
        &std::fs::read(repo().join("fixtures/profile-pack/radar-sim/pack.json")).unwrap(),
    )
    .unwrap();
    pack["entries"][0]["value"] =
        serde_json::json!({"status": "unset", "missing": "awaiting LAB-RADAR-1"});
    let p = ProfilePack::parse(&serde_json::to_vec(&pack).unwrap()).unwrap();
    assert!(matches!(
        RadarThresholds::from_pack(&p, &BuildContext::default()),
        Err(ThresholdError::Unset { .. })
    ));
    pack["entries"][0]["value"] = serde_json::json!({"status": "unverified", "value": 1.7});
    let p = ProfilePack::parse(&serde_json::to_vec(&pack).unwrap()).unwrap();
    assert!(matches!(
        RadarThresholds::from_pack(&p, &BuildContext::default()),
        Err(ThresholdError::Invalid { .. })
    ));
}

fn windows(seeds: std::ops::Range<u64>) -> Vec<LabeledWindow> {
    SceneKind::ALL
        .iter()
        .flat_map(|k| seeds.clone().map(move |s| (*k, s)))
        .map(|(k, s)| {
            let rec = synth_trace(
                k,
                SynthOptions {
                    seed: s,
                    frames: 300,
                    ..SynthOptions::default()
                },
            );
            LabeledWindow {
                truth: expected(k),
                frames: rec.frames,
                vram: rec.header.target_vram,
            }
        })
        .collect()
}

#[test]
fn calibration_recovers_working_thresholds_from_bad_ones_on_held_out_data() {
    let (good, _) = sim_thresholds();
    let bad = RadarThresholds {
        gpu_bound_busy_ratio: 0.99,
        cpu_bound_busy_ratio: 0.6,
        limited_max_busy_ratio: 0.1,
        pacing_cv: 2.0,
        ..good
    };
    let train = windows(0..12);
    let test = windows(1000..1012);
    assert!(
        evaluate(&test, &bad).accuracy() < 0.8,
        "the bad thresholds should actually be bad"
    );
    let grid = Grid {
        gpu_bound_busy_ratio: vec![0.75, 0.85, 0.95, 0.99],
        cpu_bound_busy_ratio: vec![0.6, 0.75, 0.85, 0.95],
        limited_max_busy_ratio: vec![0.1, 0.3, 0.5],
        pacing_cv: vec![0.2, 0.3, 0.5, 2.0],
    };
    let rep = held_out(&train, &test, &bad, &grid).unwrap();
    assert!(rep.test_accuracy >= 0.95, "{rep:#?}");
    assert_eq!(rep.test_matrix.total, 60);
    for k in SceneKind::ALL {
        assert!(rep.test_matrix.recall(expected(k)).unwrap() >= 0.9, "{k:?}");
    }
    // Candidate entries load back as an unverified pack.
    let entries = to_pack_entries(
        &rep.thresholds,
        "calibration:test-run",
        "builder",
        "2026-12-01",
    );
    let pack = serde_json::json!({"schema_version": 1, "pack_id": "radar.candidate", "pack_version": 1, "description": "test", "entries": entries});
    let p = ProfilePack::parse(&serde_json::to_vec(&pack).unwrap()).unwrap();
    let (t, s) = RadarThresholds::from_pack(&p, &BuildContext::default()).unwrap();
    assert_eq!(t, rep.thresholds);
    assert_eq!(s, ThresholdStatus::Unverified);
}

#[test]
fn sweep_is_deterministic() {
    let (good, _) = sim_thresholds();
    let grid = Grid {
        gpu_bound_busy_ratio: vec![0.8, 0.85],
        cpu_bound_busy_ratio: vec![0.85],
        limited_max_busy_ratio: vec![0.5],
        pacing_cv: vec![0.3],
    };
    let w = windows(0..3);
    assert_eq!(sweep(&w, &good, &grid), sweep(&w, &good, &grid));
}

#[test]
fn intervention_expectations() {
    assert_eq!(
        intervention_agrees(Bottleneck::GpuBound, 18.0, 3.0),
        Some(true)
    );
    assert_eq!(
        intervention_agrees(Bottleneck::GpuBound, 1.0, 3.0),
        Some(false)
    );
    assert_eq!(
        intervention_agrees(Bottleneck::CpuBound, 1.0, 3.0),
        Some(true)
    );
    assert_eq!(
        intervention_agrees(Bottleneck::FrameLimited, 12.0, 3.0),
        Some(false)
    );
    assert_eq!(
        intervention_agrees(Bottleneck::PacingBound, 12.0, 3.0),
        None
    );
    assert_eq!(
        intervention_agrees(Bottleneck::GpuBound, f64::NAN, 3.0),
        None
    );
}

fn fixture_path(kind: SceneKind) -> PathBuf {
    repo().join(format!(
        "fixtures/telemetry/synth-{}-seed7.jsonl",
        kind.label()
    ))
}

fn fixture_recording(kind: SceneKind) -> Recording {
    synth_trace(
        kind,
        SynthOptions {
            seed: 7,
            frames: 130,
            missing_gpu_fraction: 0.02,
            interleave_generated: false,
        },
    )
}

/// Committed replay fixtures equal the generator output byte for byte and
/// replay to the same classification. Regenerate with TORQUE_REGEN_FIXTURES=1.
#[test]
fn committed_replay_fixtures_match_and_classify() {
    for kind in SceneKind::ALL {
        let rec = fixture_recording(kind);
        let mut bytes = Vec::new();
        rec.write_to(&mut bytes).unwrap();
        let path = fixture_path(kind);
        if std::env::var_os("TORQUE_REGEN_FIXTURES").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &bytes).unwrap();
        }
        let committed =
            std::fs::read(&path).unwrap_or_else(|_| panic!("missing {}", path.display()));
        assert_eq!(committed, bytes, "{} is stale", path.display());
        let replayed = Recording::read_from(Cursor::new(committed)).unwrap();
        assert_eq!(replayed, rec);
        assert_eq!(run(&replayed).label, expected(kind), "{kind:?}");
    }
}
