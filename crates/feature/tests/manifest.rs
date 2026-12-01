#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use torque_capability::GateDecision;
use torque_feature::*;
use torque_killswitch::KillState;

const BASE: &str = r#"
id: example-feature
name: Example
tier: safe
risk: R1
matrix_refs: [3]
requires: [etw_present_events, fs_enumerate]
protected_title_policy: allowed
extension_points: [probe, actuator]
actuators: [sim.setting]
metrics: [frame_time_variance]
claims_allowed: [frame_time_consistency_measured]
rollback_test: "contract suite"
kill_switch: true
lab_protocol: docs/lab/example-feature.md
status: draft
exit_criteria:
  draft: "spec reviewed"
  simulated: "contracts pass"
  lab: "LAB receipts on owner PC"
  beta: "beta revert rate below threshold"
"#;

fn ctx() -> ValidationContext {
    ValidationContext {
        known_actuators: ["sim.setting".to_owned()].into(),
        existing_paths: ["docs/lab/example-feature.md".to_owned()].into(),
    }
}

fn base() -> FeatureManifest {
    FeatureManifest::from_yaml(BASE).unwrap()
}

fn errors(m: &FeatureManifest) -> Vec<&'static str> {
    m.validate(&ctx())
        .into_iter()
        .filter(|i| i.kind == IssueKind::Error)
        .map(|i| i.field)
        .collect()
}

#[test]
fn base_manifest_is_valid_and_round_trips() {
    let m = base();
    assert!(errors(&m).is_empty(), "{:?}", m.validate(&ctx()));
    assert_eq!(
        FeatureManifest::from_yaml(&m.to_yaml().unwrap()).unwrap(),
        m
    );
    assert_eq!(m.capabilities().len(), 2);
}

#[test]
fn every_rule_has_a_rejection_case() {
    type Mutation = Box<dyn Fn(&mut FeatureManifest)>;
    let cases: Vec<(&str, Mutation)> = vec![
        ("id", Box::new(|m| m.id = "Bad_ID".into())),
        ("name", Box::new(|m| m.name = " ".into())),
        ("tier", Box::new(|m| m.tier = TierName::Hook)),
        ("tier", Box::new(|m| m.risk = Risk::R3)),
        ("matrix_refs", Box::new(|m| m.matrix_refs = vec![51])),
        (
            "requires",
            Box::new(|m| m.requires = vec!["kernel_driver".into()]),
        ),
        ("actuators", Box::new(|m| m.actuators.clear())),
        (
            "actuators",
            Box::new(|m| m.actuators = vec!["registry.raw".into()]),
        ),
        (
            "actuators",
            Box::new(|m| {
                m.risk = Risk::R0;
                m.claims_allowed = vec![torque_policy::claims::Claim::DiagnosticOnly];
            }),
        ),
        (
            "claims_allowed",
            Box::new(|m| {
                m.risk = Risk::R0;
                m.actuators.clear();
                m.extension_points = vec![ExtensionPoint::Probe];
            }),
        ),
        (
            "rollback_test",
            Box::new(|m| m.rollback_test = "n/a".into()),
        ),
        (
            "lab_protocol",
            Box::new(|m| m.lab_protocol = "docs/lab/missing.md".into()),
        ),
        (
            "lab_protocol",
            Box::new(|m| m.lab_protocol = "README.md".into()),
        ),
        ("kill_switch", Box::new(|m| m.kill_switch = false)),
        ("metrics", Box::new(|m| m.metrics.clear())),
        ("claims_allowed", Box::new(|m| m.claims_allowed.clear())),
        ("extension_points", Box::new(|m| m.extension_points.clear())),
        (
            "protected_title_policy",
            Box::new(|m| m.tier = TierName::Overlay),
        ),
        (
            "status",
            Box::new(|m| {
                m.tier = TierName::Lab;
                m.status = Stage::Beta;
                m.claims_allowed = vec![torque_policy::claims::Claim::DiagnosticOnly];
            }),
        ),
        (
            "exit_criteria",
            Box::new(|m| {
                m.exit_criteria.remove(&Stage::Lab);
            }),
        ),
        ("demotion", Box::new(|m| m.status = Stage::Beta)),
        (
            "demotion",
            Box::new(|m| m.demotion.max_revert_rate = Some(1.5)),
        ),
    ];
    for (field, mutate) in cases {
        let mut m = base();
        mutate(&mut m);
        assert!(
            errors(&m).contains(&field),
            "expected {field} error, got {:?}",
            m.validate(&ctx())
        );
    }
}

#[test]
fn unknown_yaml_fields_and_values_are_rejected() {
    assert!(FeatureManifest::from_yaml(&format!("{BASE}\nauto_apply: true\n")).is_err());
    assert!(FeatureManifest::from_yaml(&BASE.replace("risk: R1", "risk: R9")).is_err());
    assert!(FeatureManifest::from_yaml(
        &BASE.replace("[frame_time_consistency_measured]", "[boosts_fps]")
    )
    .is_err());
}

#[test]
fn promotion_is_one_step_at_a_time() {
    assert_eq!(
        promote(Stage::Draft, Stage::Simulated),
        Ok(Stage::Simulated)
    );
    assert!(promote(Stage::Draft, Stage::Lab).is_err());
    assert!(promote(Stage::Lab, Stage::Simulated).is_err());
    assert!(promote(Stage::Ga, Stage::Ga).is_err());
}

#[test]
fn demotion_follows_thresholds_and_never_below_draft() {
    let mut m = base();
    m.status = Stage::Beta;
    m.demotion = DemotionThresholds {
        max_revert_rate: Some(0.05),
        max_regression_rate: Some(0.02),
    };
    let ok = ObservedRates {
        revert_rate: 0.01,
        regression_rate: 0.0,
        sessions: 100,
    };
    assert_eq!(should_demote(&m, &ok), None);
    let bad = ObservedRates {
        revert_rate: 0.2,
        ..ok
    };
    assert_eq!(should_demote(&m, &bad), Some(Stage::Lab));
    assert_eq!(
        should_demote(&m, &ObservedRates { sessions: 0, ..bad }),
        None
    );
    m.status = Stage::Draft;
    assert_eq!(should_demote(&m, &bad), None);
}

#[test]
fn decision_composes_all_gates() {
    let mut m = base();
    m.status = Stage::Ga;
    let enabled = GateDecision::Enabled;
    assert_eq!(
        decide(&m, RuntimeMode::General, &enabled, KillState::Enabled),
        FeatureDecision::Run
    );
    let advisory = GateDecision::AdvisoryOnly {
        unverified_classes: vec![],
    };
    assert!(matches!(
        decide(&m, RuntimeMode::General, &advisory, KillState::Enabled),
        FeatureDecision::AdvisoryOnly { .. }
    ));
    assert!(matches!(
        decide(&m, RuntimeMode::General, &advisory, KillState::Paused),
        FeatureDecision::Off { .. }
    ));
    let disabled = GateDecision::Disabled {
        unmet: vec![],
        unverified_classes: vec![],
    };
    assert!(matches!(
        decide(&m, RuntimeMode::General, &disabled, KillState::Enabled),
        FeatureDecision::Off { .. }
    ));
    m.status = Stage::Lab;
    for (mode, runs) in [
        (RuntimeMode::Simulator, true),
        (RuntimeMode::Lab, true),
        (RuntimeMode::Beta, false),
        (RuntimeMode::General, false),
    ] {
        assert_eq!(
            decide(&m, mode, &enabled, KillState::Enabled) == FeatureDecision::Run,
            runs,
            "{mode:?}"
        );
    }
    let _ = BTreeSet::<String>::new();
}
