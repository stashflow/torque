//! P3 acceptance: an end-to-end simulated experiment produces CI-backed
//! receipts; the report generator refuses summed gains and unlabeled
//! generated frames.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use torque_hwsim::sim_bench::*;
use torque_policy::claims::Claim;
use torque_proof::analysis::*;
use torque_proof::design::*;
use torque_proof::report::*;
use torque_proof::runner::*;
use torque_stats::{BootstrapConfig, LowDefinition};
use torque_telemetry::recording::Provenance;

fn design(id: &str) -> Design {
    Design {
        experiment_id: format!("exp-{id}"),
        feature_id: id.into(),
        scene: "sim-scene".into(),
        primary: Metric::AverageFps,
        guards: vec![
            GuardMetric {
                metric: Metric::Low1Fps,
                tolerance_percent: 2.0,
            },
            GuardMetric {
                metric: Metric::EndTemperatureC,
                tolerance_percent: 5.0,
            },
        ],
        blocks: 8,
        order: Order::Abba,
        warmup_ms: 500.0,
        run_ms: 5000.0,
        thermal: ThermalGate {
            max_start_c: Some(60.0),
            match_band_c: Some(4.0),
            max_cooldowns: 5,
        },
        low_definition: LowDefinition::MeanOfSlowest,
        bootstrap: BootstrapConfig {
            resamples: 2000,
            ..BootstrapConfig::default()
        },
    }
}

fn run(d: &Design, model: BenchModel, seed: u64) -> (Receipt, SimBench) {
    let mut bench = SimBench::new(model, seed);
    let log = run_experiment(d, &mut bench).unwrap();
    let r = analyse(d, &log, Provenance::Simulated).unwrap();
    (r, bench)
}

fn finalized(mut rs: Vec<Receipt>) -> Vec<Receipt> {
    finalize(&mut rs, 0.05).unwrap();
    rs
}

#[test]
fn real_effect_is_proven_with_ci_and_bench_ends_at_baseline() {
    let (r, bench) = run(
        &design("tweak"),
        BenchModel {
            treatment_effect: -0.05,
            ..BenchModel::default()
        },
        1,
    );
    let r = finalized(vec![r]).remove(0);
    assert_eq!(r.verdict, FinalVerdict::Proven, "{r:#?}");
    assert!(r.primary.result.ci.lower > 0.0);
    let gain = r.primary.result.relative_difference.unwrap();
    assert!((0.03..0.08).contains(&gain), "{gain}");
    assert_eq!(r.thermal, ThermalControl::Verified);
    assert_eq!(r.frame_scope, FrameScope::RenderedOnly);
    assert!(
        !bench.treated(),
        "experiment must leave the system at baseline"
    );
    assert!(bench.journal_records() > 0, "arm switches were journaled");
}

#[test]
fn no_effect_is_reported_as_no_measurable_gain() {
    let (r, _) = run(&design("placebo"), BenchModel::default(), 2);
    let r = finalized(vec![r]).remove(0);
    assert_eq!(r.verdict, FinalVerdict::NoMeasurableGain, "{r:#?}");
    let text = render(&Report {
        audience: Audience::Internal,
        receipts: std::slice::from_ref(&r),
        stack: None,
        displayed: None,
        image_quality_tradeoffs: vec![],
        claims_allowed: vec![Claim::RenderedFpsMeasured],
    })
    .unwrap();
    assert!(text.contains("No measurable gain"), "{text}");
    assert!(text.starts_with("SIMULATED"), "{text}");
}

#[test]
fn abba_does_not_mistake_thermal_drift_for_an_effect() {
    let d = Design {
        thermal: ThermalGate::default(),
        ..design("drift")
    };
    let model = BenchModel {
        thermal_slowdown_per_c: 0.02,
        heat_per_run_c: 1.0,
        ..BenchModel::default()
    };
    let (r, _) = run(&d, model, 3);
    assert_eq!(r.verdict, FinalVerdict::NoMeasurableGain, "{r:#?}");
    assert_eq!(r.thermal, ThermalControl::NotVerified, "gate unset");
}

#[test]
fn regression_and_guards_block_a_gain() {
    let (r, _) = run(
        &design("slow"),
        BenchModel {
            treatment_effect: 0.05,
            ..BenchModel::default()
        },
        4,
    );
    assert_eq!(r.verdict, FinalVerdict::Regression);
    // Faster on average but with stutter spikes: the 1% low guard blocks it.
    let (r, _) = run(
        &design("spiky"),
        BenchModel {
            treatment_effect: -0.06,
            treated_spike_every: 50,
            ..BenchModel::default()
        },
        5,
    );
    assert_eq!(r.verdict, FinalVerdict::BlockedByGuard, "{r:#?}");
    assert!(r.guards.iter().any(|g| matches!(
        g,
        GuardOutcome::Violated {
            metric: Metric::Low1Fps,
            ..
        }
    )));
    // Faster but crashes: blocked.
    let (r, _) = run(
        &design("crashy"),
        BenchModel {
            treatment_effect: -0.05,
            crash_when_treated: true,
            ..BenchModel::default()
        },
        6,
    );
    assert_eq!(r.verdict, FinalVerdict::BlockedByGuard);
    assert!(r.treatment_crashes > 0);
}

#[test]
fn thermal_gate_cools_down_or_aborts_and_still_restores_baseline() {
    // Heat soak forces cool-downs but the experiment completes.
    let model = BenchModel {
        treatment_effect: -0.05,
        heat_per_run_c: 3.0,
        ..BenchModel::default()
    };
    let mut bench = SimBench::new(model, 7);
    let log = run_experiment(&design("hot"), &mut bench).unwrap();
    assert!(log.runs.iter().any(|r| r.cooldowns > 0));
    // A machine that never cools aborts, and the change is reverted anyway.
    let stuck = BenchModel {
        heat_per_run_c: 20.0,
        cooldown_c: 0.0,
        ..BenchModel::default()
    };
    let mut bench = SimBench::new(stuck, 8);
    assert!(matches!(
        run_experiment(&design("stuck"), &mut bench),
        Err(RunError::Thermal { .. })
    ));
    assert!(!bench.treated());
    // No temperature source: runs proceed, receipt says thermal not verified,
    // and the temperature guard is reported as not evaluated.
    let (r, _) = run(
        &design("blind"),
        BenchModel {
            treatment_effect: -0.05,
            has_temperature: false,
            ..BenchModel::default()
        },
        9,
    );
    assert_eq!(r.thermal, ThermalControl::NotVerified);
    assert!(r.guards.iter().any(|g| matches!(
        g,
        GuardOutcome::NotEvaluated {
            metric: Metric::EndTemperatureC
        }
    )));
}

#[test]
fn holm_correction_is_applied_across_all_features() {
    let strong = run(
        &design("strong"),
        BenchModel {
            treatment_effect: -0.08,
            ..BenchModel::default()
        },
        10,
    )
    .0;
    let mut weak_runs: Vec<Receipt> = (0..40)
        .map(|s| {
            run(
                &Design {
                    blocks: 3,
                    ..design("weak")
                },
                BenchModel {
                    treatment_effect: -0.008,
                    ..BenchModel::default()
                },
                100 + s,
            )
            .0
        })
        .filter(|r| r.verdict == FinalVerdict::Proven)
        .collect();
    assert!(
        !weak_runs.is_empty(),
        "need a marginal provisional win to test the correction"
    );
    let weak = weak_runs.remove(0);
    let others: Vec<Receipt> = (0..4)
        .map(|s| run(&design("noise"), BenchModel::default(), 200 + s).0)
        .collect();
    let mut all = vec![strong, weak];
    all.extend(others);
    let all = finalized(all);
    assert_eq!(all[0].verdict, FinalVerdict::Proven);
    assert!(all.iter().all(|r| r.holm_adjusted_p.is_some()));
    assert!(all[1].holm_adjusted_p.unwrap() >= all[1].primary.result.p_value);
}

fn proven() -> Receipt {
    finalized(vec![
        run(
            &design("tweak"),
            BenchModel {
                treatment_effect: -0.05,
                ..BenchModel::default()
            },
            1,
        )
        .0,
    ])
    .remove(0)
}

fn report(
    receipts: &[Receipt],
    displayed: Option<DisplayedFps>,
    claims: Vec<Claim>,
    audience: Audience,
) -> Result<String, ClaimViolation> {
    render(&Report {
        audience,
        receipts,
        stack: None,
        displayed,
        image_quality_tradeoffs: vec![],
        claims_allowed: claims,
    })
}

#[test]
fn report_generator_enforces_the_claims_policy() {
    let r = proven();
    let claims = vec![
        Claim::RenderedFpsMeasured,
        Claim::LowsMeasured,
        Claim::DisplayedFpsGeneratedLabeled,
    ];
    let ok = report(
        std::slice::from_ref(&r),
        None,
        claims.clone(),
        Audience::Internal,
    )
    .unwrap();
    assert!(
        ok.contains("Average rendered FPS +")
            && ok.contains("95% CI")
            && ok.contains("Holm-adjusted p"),
        "{ok}"
    );
    assert!(ok.contains("one machine"));

    // Never summed.
    assert_eq!(
        combine_individual(&[r.clone(), r.clone()]),
        Err(ClaimViolation::SummedGains)
    );
    let two = report(
        &[r.clone(), r.clone()],
        None,
        claims.clone(),
        Audience::Internal,
    )
    .unwrap();
    assert!(two.contains("not additive"), "{two}");

    // Generated frames: unknown is refused; known is labeled; untracked frame scope is refused.
    let unknown = DisplayedFps {
        value: 240.0,
        includes_generated: None,
        generator: None,
    };
    assert_eq!(
        report(
            std::slice::from_ref(&r),
            Some(unknown),
            claims.clone(),
            Audience::Internal
        ),
        Err(ClaimViolation::GeneratedFramesUnknown)
    );
    let gen = DisplayedFps {
        value: 240.0,
        includes_generated: Some(true),
        generator: Some("AMD AFMF".into()),
    };
    let labeled = report(
        std::slice::from_ref(&r),
        Some(gen.clone()),
        claims.clone(),
        Audience::Internal,
    )
    .unwrap();
    assert!(
        labeled.contains("GENERATED") && labeled.contains("not rendered FPS"),
        "{labeled}"
    );
    let mut untracked = r.clone();
    untracked.frame_scope = FrameScope::Untracked;
    assert_eq!(
        report(&[untracked], Some(gen), claims.clone(), Audience::Internal),
        Err(ClaimViolation::UntrackedWithGeneration)
    );

    // FPS wording needs an FPS claim; simulated data never reaches a Rig Report;
    // unfinalized receipts are refused.
    assert!(matches!(
        report(
            std::slice::from_ref(&r),
            None,
            vec![Claim::DiagnosticOnly],
            Audience::Internal
        ),
        Err(ClaimViolation::Copy(..))
    ));
    assert_eq!(
        report(
            std::slice::from_ref(&r),
            None,
            claims.clone(),
            Audience::RigReport
        ),
        Err(ClaimViolation::SimulatedInRigReport)
    );
    let mut raw = r.clone();
    raw.holm_adjusted_p = None;
    assert!(matches!(
        report(&[raw], None, claims, Audience::Internal),
        Err(ClaimViolation::NotFinalized(_))
    ));
}

#[test]
fn schedules_are_deterministic_and_balanced() {
    let d = Design {
        order: Order::RandomizedPairs { seed: 9 },
        blocks: 40,
        ..design("x")
    };
    assert_eq!(d.schedule(), d.schedule());
    let firsts_a = d.schedule().iter().filter(|b| b[0] == Arm::A).count();
    assert!((10..=30).contains(&firsts_a), "{firsts_a}");
    assert!(design("x")
        .schedule()
        .iter()
        .all(|b| b == &vec![Arm::A, Arm::B, Arm::B, Arm::A]));
    assert!(Design {
        blocks: 1,
        ..design("x")
    }
    .validate()
    .is_err());
    assert!(Design {
        run_ms: 100.0,
        warmup_ms: 200.0,
        ..design("x")
    }
    .validate()
    .is_err());
}
