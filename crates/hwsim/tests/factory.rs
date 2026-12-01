//! P0B acceptance: the toy R1 feature and the toy rule pack pass every
//! contract test, and the feature works end to end through the journaled
//! engine and the Change Ledger.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use serde_json::json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use torque_actuator::*;
use torque_capability::{evaluate_gate, CapabilityMap, FeatureGateSpec};
use torque_contract::*;
use torque_feature::*;
use torque_hwsim::*;
use torque_journal::ledger::{build_ledger, LedgerStatus};
use torque_journal::MemStorage;
use torque_killswitch::KillState;
use torque_rules::{load_signed, Facts, Limits};
use torque_signing::{domain, signed_message, SignatureEnvelope, TrustedKeys, SIGNATURE_FORMAT};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn feature_dir() -> PathBuf {
    repo().join("features/toy-refresh-fix")
}

/// A world with a 144 Hz-capable simulated display running at 60 Hz.
struct DisplayWorld {
    sim: SimHandle,
}

impl ContractWorld for DisplayWorld {
    type State = SimSystem;

    fn new_world() -> Self {
        let mut s = SimSystem::preset_single_ccd_amd();
        s.settings.insert("display/refresh_hz".into(), json!(60));
        s.settings
            .insert("display/max_refresh_hz".into(), json!(144));
        Self {
            sim: SimHandle::new(s),
        }
    }

    fn registry(&self) -> ActuatorRegistry {
        let mut r = ActuatorRegistry::new();
        r.register(Box::new(SimSettingActuator::new(self.sim.clone())))
            .unwrap();
        r
    }

    fn observe(&self) -> SimSystem {
        self.sim.snapshot_system()
    }

    fn capabilities(&self) -> CapabilityMap {
        self.sim.lock().capability_map()
    }

    fn hardware_key(&self) -> String {
        self.sim.lock().hardware_key()
    }
}

fn change(target: &str, value: serde_json::Value) -> ChangeRequest {
    ChangeRequest {
        actuator_id: SimSettingActuator::ID.into(),
        target: Target(target.into()),
        intended: SimSettingActuator::present(value),
        why_key: "ledger.toy.refresh_to_max".into(),
    }
}

fn manifest() -> FeatureManifest {
    FeatureManifest::from_yaml(
        &std::fs::read_to_string(feature_dir().join("feature.yaml")).unwrap(),
    )
    .unwrap()
}

fn validation_ctx() -> ValidationContext {
    let world = DisplayWorld::new_world();
    let reg = world.registry();
    let known_actuators = [SimSettingActuator::ID]
        .iter()
        .filter(|id| reg.get(id).is_some())
        .map(|s| (*s).to_owned())
        .collect();
    let m = manifest();
    let existing_paths = [m.lab_protocol.clone()]
        .into_iter()
        .filter(|p| Path::new(&repo().join(p)).is_file())
        .collect();
    ValidationContext {
        known_actuators,
        existing_paths,
    }
}

const SEED: [u8; 32] = [11u8; 32];

fn signed_rule_pack() -> torque_rules::CompiledPack {
    let payload = std::fs::read(feature_dir().join("rules.json")).unwrap();
    let sk = SigningKey::from_bytes(&SEED);
    let env = SignatureEnvelope {
        format: SIGNATURE_FORMAT.into(),
        algorithm: "ed25519".into(),
        key_id: "toy-test".into(),
        signature_hex: hex::encode(
            sk.sign(&signed_message(domain::RULE_PACK, "toy-test", &payload))
                .to_bytes(),
        ),
    };
    let mut keys = TrustedKeys::new();
    keys.add_hex("toy-test", &hex::encode(sk.verifying_key().to_bytes()))
        .unwrap();
    let known: BTreeSet<String> = [SimSettingActuator::ID.to_owned()].into();
    load_signed(&payload, &env, &keys, &known, &Limits::default()).unwrap()
}

fn probe_facts(world: &DisplayWorld) -> Facts {
    let mut p = SimDisplayProbe::new(world.sim.clone());
    let facts: Facts = p.collect().unwrap().into_iter().collect();
    assert_eq!(facts.keys().cloned().collect::<Vec<_>>(), {
        let mut v = p.provides();
        v.sort();
        v
    });
    facts
}

#[test]
fn toy_manifest_is_valid() {
    let issues = manifest().validate(&validation_ctx());
    assert!(manifest().is_valid(&validation_ctx()), "{issues:#?}");
}

#[test]
fn toy_actuator_passes_the_d3_6_contract() {
    run_actuator_contract::<DisplayWorld>(&ActuatorContractSpec {
        actuator_id: SimSettingActuator::ID.into(),
        sample_changes: vec![
            change("display/refresh_hz", json!(144)),
            change("display/new_flag", json!(true)),
        ],
        forbidden_changes: vec![
            change("security/realtime_protection", json!(false)),
            change("boot/testsigning", json!(true)),
            change("update/pause", json!(true)),
            change("display/bad\nkey", json!(1)),
            ChangeRequest {
                intended: torque_actuator::StateSnapshot(
                    json!({"present": true, "value": {"nested": 1}}),
                ),
                ..change("display/refresh_hz", json!(0))
            },
        ],
    })
    .assert_passed();
}

#[test]
fn toy_rule_pack_passes_the_rule_contract() {
    let compiled = signed_rule_pack();
    let world = DisplayWorld::new_world();
    let below = probe_facts(&world);
    world
        .sim
        .lock()
        .settings
        .insert("display/refresh_hz".into(), json!(144));
    let at_max = probe_facts(&world);
    world.sim.lock().settings.remove("display/refresh_hz");
    let unreadable = probe_facts(&world);
    run_rule_pack_contract::<DisplayWorld>(
        &compiled,
        &[below, at_max, unreadable],
        &Limits::default(),
    )
    .assert_passed();
}

#[test]
fn end_to_end_probe_rule_engine_ledger_undo() {
    let world = DisplayWorld::new_world();
    let before = world.observe();
    let m = manifest();
    let caps = world.capabilities();
    let gate = evaluate_gate(
        &FeatureGateSpec {
            feature_id: m.id.clone(),
            requires: m.capabilities(),
            vendor_sensitive_classes: vec![],
            has_advisory_mode: true,
        },
        &caps,
        &BTreeSet::new(),
    );
    assert_eq!(
        decide(&m, RuntimeMode::Simulator, &gate, KillState::Enabled),
        FeatureDecision::Run
    );
    // A simulated-stage feature never runs for real users, and the kill switch wins.
    assert!(matches!(
        decide(&m, RuntimeMode::General, &gate, KillState::Enabled),
        FeatureDecision::Off { .. }
    ));
    assert!(matches!(
        decide(&m, RuntimeMode::Simulator, &gate, KillState::Paused),
        FeatureDecision::Off { .. }
    ));

    let analyzer = RulePackAnalyzer {
        compiled: signed_rule_pack(),
        feature: m,
        limits: Limits::default(),
        provenance: torque_api::Provenance::Simulated,
    };
    let (findings, proposals, _) = analyzer.run(&probe_facts(&world));
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].claims_allowed,
        vec!["diagnostic_only".to_owned()]
    );
    assert_eq!(findings[0].provenance, torque_api::Provenance::Simulated);
    assert_eq!(proposals.len(), 1);

    let (mut engine, _) =
        Engine::start(MemStorage::new(), world.registry(), Box::new(FixedClock(5))).unwrap();
    engine.begin_session().unwrap();
    let p = &proposals[0];
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: world.hardware_key(),
        title: None,
        lab_opt_in: false,
    };
    let out = engine
        .apply_change(
            &ChangeRequest {
                actuator_id: p.actuator_id.clone(),
                target: Target(p.target.clone()),
                intended: StateSnapshot(p.intended.clone()),
                why_key: p.why_key.clone(),
            },
            &ctx,
        )
        .unwrap();
    assert!(matches!(out, ApplyOutcome::Applied { .. }));
    assert_eq!(world.sim.lock().settings["display/refresh_hz"], json!(144));

    // The finding no longer fires once fixed.
    assert!(analyzer.run(&probe_facts(&world)).0.is_empty());

    let ledger = build_ledger(engine.journal().records());
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].status, LedgerStatus::Active);
    assert_eq!(
        ledger[0].why_key.as_deref(),
        Some("ledger.toy.refresh_to_max")
    );

    engine.undo_everything().unwrap();
    assert_eq!(world.observe(), before);
    assert_eq!(
        build_ledger(engine.journal().records())[0].status,
        LedgerStatus::Reverted
    );
}
