//! P4 acceptance: the controller, simulated against GPU-bound traces,
//! reduces queue depth without reducing throughput beyond tolerance; step
//! response and oscillation tests; revert tests.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use torque_hwsim::sim_queue::*;
use torque_queuezero::actuation::*;
use torque_queuezero::controller::*;
use torque_queuezero::estimate::*;

fn gpu_bound(seed: u64) -> PipelineSim {
    PipelineSim::new(Pipeline {
        cpu_ms: 6.0,
        gpu_ms: 10.0,
        max_queue: 3,
        noise: 0.03,
        seed,
    })
}

#[test]
fn uncapped_gpu_bound_pipeline_has_a_deep_queue() {
    let mut p = gpu_bound(1);
    p.run(200, None);
    let e = estimate(&p.run(600, None)).unwrap();
    assert!(e.median_queue_frames >= 1.5, "{e:?}");
    assert!((90.0..110.0).contains(&e.fps), "{e:?}");
}

/// Closed loop: returns (uncapped estimate, final estimate, margin history).
fn closed_loop(
    p: &mut PipelineSim,
    cfg: &ControllerConfig,
    windows: usize,
) -> (QueueEstimate, QueueEstimate, Vec<f64>) {
    p.run(200, None);
    let base = estimate(&p.run(600, None)).unwrap();
    let mut s = ControllerState {
        margin: 0.0,
        reference_fps: base.fps,
    };
    let mut cap = base.fps;
    let mut margins = Vec::new();
    let mut last = base;
    for _ in 0..windows {
        last = estimate(&p.run(240, Some(cap))).unwrap();
        let (ns, c) = step(
            cfg,
            s,
            Observation {
                median_queue_frames: last.median_queue_frames,
                fps: last.fps,
            },
        );
        s = ns;
        cap = c;
        margins.push(s.margin);
    }
    (base, last, margins)
}

#[test]
fn controller_drains_the_queue_within_throughput_tolerance() {
    let cfg = ControllerConfig::default();
    for seed in 0..5 {
        let (base, fin, _) = closed_loop(&mut gpu_bound(seed), &cfg, 30);
        assert!(
            fin.median_queue_frames <= cfg.target_queue_frames + cfg.dead_band_frames,
            "seed {seed}: {fin:?}"
        );
        assert!(
            fin.fps >= base.fps * (1.0 - cfg.max_throughput_loss - 0.01),
            "seed {seed}: {base:?} -> {fin:?}"
        );
        let (lb, lf) = (
            base.median_latency_proxy_ms.unwrap(),
            fin.median_latency_proxy_ms.unwrap(),
        );
        assert!(lf < lb * 0.8, "latency proxy should fall: {lb} -> {lf}");
    }
}

fn reversals(m: &[f64]) -> usize {
    let d: Vec<f64> = m
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|x| x.abs() > 1e-12)
        .collect();
    d.windows(2)
        .filter(|w| w[0].signum() != w[1].signum())
        .count()
}

#[test]
fn step_response_reconverges_without_oscillation() {
    let cfg = ControllerConfig::default();
    let mut p = gpu_bound(9);
    let (_, _, m1) = closed_loop(&mut p, &cfg, 30);
    assert!(reversals(&m1[10..]) <= 3, "settled loop hunts: {m1:?}");
    // GPU load jumps 20%: re-measure the reference (scene change) and settle again.
    p.p.gpu_ms = 12.0;
    let (base, fin, m2) = closed_loop(&mut p, &cfg, 40);
    assert!(
        fin.median_queue_frames <= cfg.target_queue_frames + cfg.dead_band_frames,
        "{fin:?}"
    );
    assert!(fin.fps >= base.fps * (1.0 - cfg.max_throughput_loss - 0.01));
    let settle = m2
        .iter()
        .position(|m| (m - m2[m2.len() - 1]).abs() < 1e-9)
        .unwrap();
    assert!(settle < 25, "took {settle} windows: {m2:?}");
    assert!(reversals(&m2[settle..]) <= 3);
}

#[test]
fn cpu_bound_pipeline_is_left_alone() {
    let mut p = PipelineSim::new(Pipeline {
        cpu_ms: 12.0,
        gpu_ms: 6.0,
        max_queue: 3,
        noise: 0.03,
        seed: 3,
    });
    let (base, fin, margins) = closed_loop(&mut p, &ControllerConfig::default(), 20);
    assert!(base.median_queue_frames < 0.5, "{base:?}");
    assert!(
        margins.iter().all(|m| *m == 0.0),
        "no cap needed: {margins:?}"
    );
    assert!((fin.fps - base.fps).abs() / base.fps < 0.02);
}

#[test]
fn invalid_observations_change_nothing_and_never_raise_fps() {
    let cfg = ControllerConfig::default();
    let s = ControllerState {
        margin: 0.05,
        reference_fps: 100.0,
    };
    for obs in [
        Observation {
            median_queue_frames: f64::NAN,
            fps: 100.0,
        },
        Observation {
            median_queue_frames: 1.0,
            fps: 0.0,
        },
        Observation {
            median_queue_frames: 1.0,
            fps: f64::INFINITY,
        },
    ] {
        assert_eq!(step(&cfg, s, obs).0, s);
    }
    let (_, cap) = step(
        &cfg,
        s,
        Observation {
            median_queue_frames: 3.0,
            fps: 99.0,
        },
    );
    assert!(
        cap <= s.reference_fps,
        "Queue Zero never raises the frame rate"
    );
}

#[test]
fn feature_disables_itself_without_a_cap_path() {
    let paths = cap_paths(&CapInputs {
        title: Some("fortnite".into()),
        game_frame_limit_key_verified: false,
        cleared_vendor_sdks: vec![],
        gpu_vendors: vec!["amd".into()],
    });
    assert_eq!(paths.len(), 2);
    assert!(!any_available(&paths));
    assert!(paths.iter().all(|p| !p.reason.is_empty()));
    let ok = cap_paths(&CapInputs {
        title: Some("t".into()),
        game_frame_limit_key_verified: true,
        ..CapInputs::default()
    });
    assert!(any_available(&ok));
}

#[test]
fn cap_changes_revert_to_baseline_through_the_engine() {
    use serde_json::json;
    use torque_actuator::*;
    use torque_hwsim::*;
    let sim = SimHandle::new(SimSystem::preset_single_ccd_amd());
    sim.lock()
        .settings
        .insert("game/frame_limit".into(), json!(0));
    let before = sim.snapshot_system();
    let mut reg = ActuatorRegistry::new();
    reg.register(Box::new(SimSettingActuator::new(sim.clone())))
        .unwrap();
    let (mut engine, _) = Engine::start(
        torque_journal::MemStorage::new(),
        reg,
        Box::new(FixedClock(1)),
    )
    .unwrap();
    engine.begin_session().unwrap();
    let caps = sim.lock().capability_map();
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "k".into(),
        title: None,
        lab_opt_in: false,
    };
    for cap in [97, 95, 96] {
        engine
            .apply_change(
                &ChangeRequest {
                    actuator_id: SimSettingActuator::ID.into(),
                    target: Target("game/frame_limit".into()),
                    intended: SimSettingActuator::present(json!(cap)),
                    why_key: "ledger.queue_zero.cap".into(),
                },
                &ctx,
            )
            .unwrap();
    }
    assert_eq!(engine.undo_everything().unwrap().failed, vec![]);
    assert_eq!(sim.snapshot_system(), before);
}
