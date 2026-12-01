//! P2 acceptance: every actuator passes apply->verify->revert->diff (the D3.6
//! contract), denylists hold, the protected-title classifier fails closed,
//! and the "already healthy" path reports honestly.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use torque_actuator::*;
use torque_capability::CapabilityMap;
use torque_contract::*;
use torque_hwsim::sim_platform::*;
use torque_hwsim::SimSystem;
use torque_profiles::{BuildContext, ProfilePack};
use torque_system::actuators::*;
use torque_system::catalog::*;
use torque_system::classifier::*;
use torque_system::quiet::*;
use torque_system::rig_doctor::*;
use torque_system::*;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn test_key() -> RegKey {
    RegKey {
        hive: Hive::CurrentUser,
        path: r"Software\TorqueTest".into(),
        value_name: "Setting".into(),
    }
}

/// Shipped catalog (all unverified) plus one verified test-only entry.
fn catalog() -> TweakCatalog {
    let mut c = TweakCatalog::from_pack(
        &ProfilePack::parse(
            &std::fs::read(repo().join("features/clean-lane/tweaks.pack.json")).unwrap(),
        )
        .unwrap(),
        &BuildContext::default(),
    );
    c.tweaks.push(Tweak {
        id: "tweak.test.verified".into(),
        spec: TweakSpec {
            key: test_key(),
            value: RegValue::Dword(1),
            requires_reboot: false,
            feature: "test".into(),
            hypothesis: "test".into(),
        },
        verified: true,
    });
    c
}

struct SysWorld {
    sim: SimPlatformHandle,
    launched: Arc<Mutex<BTreeSet<u32>>>,
}

impl ContractWorld for SysWorld {
    type State = SimPlatform;

    fn new_world() -> Self {
        Self {
            sim: SimPlatformHandle::new(SimPlatform::desktop()),
            launched: Arc::new(Mutex::new([4242].into())),
        }
    }

    fn registry(&self) -> ActuatorRegistry {
        let shared = SharedPlatform::new(Box::new(self.sim.clone()));
        let mut r = ActuatorRegistry::new();
        r.register(Box::new(RegistryValueActuator {
            platform: shared.clone(),
            catalog: Arc::new(catalog()),
        }))
        .unwrap();
        r.register(Box::new(PowerPlanActuator {
            platform: shared.clone(),
        }))
        .unwrap();
        r.register(Box::new(DisplayRefreshActuator {
            platform: shared.clone(),
        }))
        .unwrap();
        r.register(Box::new(ServiceQuiesceActuator {
            platform: shared.clone(),
            lists: Arc::new(Mutex::new(QuietLists::new([
                "WSearch",
                "ExampleUpdater",
                "WinDefend",
            ]))),
        }))
        .unwrap();
        r.register(Box::new(CpuSetsActuator {
            platform: shared,
            launched: self.launched.clone(),
        }))
        .unwrap();
        r
    }

    fn observe(&self) -> SimPlatform {
        self.sim.lock().clone()
    }

    fn capabilities(&self) -> CapabilityMap {
        SimSystem::preset_single_ccd_amd().capability_map()
    }

    fn hardware_key(&self) -> String {
        "sim-desktop".into()
    }
}

fn req(actuator: &str, target: &str, intended: StateSnapshot) -> ChangeRequest {
    ChangeRequest {
        actuator_id: actuator.into(),
        target: Target(target.into()),
        intended,
        why_key: "test.why".into(),
    }
}

fn mode(hz: u32) -> DisplayMode {
    DisplayMode {
        width: 1920,
        height: 1080,
        refresh_hz: hz,
        bits_per_pixel: 32,
    }
}

#[test]
fn registry_actuator_contract() {
    let t = test_key().to_target();
    let mpo = RegKey {
        hive: Hive::LocalMachine,
        path: r"SOFTWARE\Microsoft\Windows\Dwm".into(),
        value_name: "OverlayTestMode".into(),
    };
    let defender = RegKey {
        hive: Hive::LocalMachine,
        path: r"SOFTWARE\Policies\Microsoft\Windows Defender".into(),
        value_name: "DisableAntiSpyware".into(),
    };
    run_actuator_contract::<SysWorld>(&ActuatorContractSpec {
        actuator_id: RegistryValueActuator::ID.into(),
        sample_changes: vec![req(
            RegistryValueActuator::ID,
            &t,
            RegistryValueActuator::encode(Some(&RegValue::Dword(1))),
        )],
        forbidden_changes: vec![
            // Shipped catalog entry, but unverified -> refused.
            req(
                RegistryValueActuator::ID,
                &mpo.to_target(),
                RegistryValueActuator::encode(Some(&RegValue::Dword(5))),
            ),
            // Verified key with a value not in the catalog.
            req(
                RegistryValueActuator::ID,
                &t,
                RegistryValueActuator::encode(Some(&RegValue::Dword(7))),
            ),
            // Never-list area, refused by the policy engine before anything else.
            req(
                RegistryValueActuator::ID,
                &defender.to_target(),
                RegistryValueActuator::encode(Some(&RegValue::Dword(1))),
            ),
            // Deleting is revert-only.
            req(
                RegistryValueActuator::ID,
                &t,
                RegistryValueActuator::encode(None),
            ),
            req(
                RegistryValueActuator::ID,
                "HKCR\\x::y",
                RegistryValueActuator::encode(Some(&RegValue::Dword(1))),
            ),
        ],
    })
    .assert_passed();
}

#[test]
fn power_plan_contract() {
    run_actuator_contract::<SysWorld>(&ActuatorContractSpec {
        actuator_id: PowerPlanActuator::ID.into(),
        sample_changes: vec![
            req(
                PowerPlanActuator::ID,
                "active",
                PowerPlanActuator::state(SCHEME_HIGH_PERFORMANCE),
            ),
            req(
                PowerPlanActuator::ID,
                "active",
                PowerPlanActuator::state(SCHEME_POWER_SAVER),
            ),
        ],
        forbidden_changes: vec![
            req(
                PowerPlanActuator::ID,
                "active",
                PowerPlanActuator::state("00000000-0000-0000-0000-000000000001"),
            ),
            req(
                PowerPlanActuator::ID,
                "active",
                StateSnapshot(json!({"scheme": "not-a-guid"})),
            ),
            req(
                PowerPlanActuator::ID,
                "other",
                PowerPlanActuator::state(SCHEME_HIGH_PERFORMANCE),
            ),
        ],
    })
    .assert_passed();
}

#[test]
fn display_refresh_contract() {
    run_actuator_contract::<SysWorld>(&ActuatorContractSpec {
        actuator_id: DisplayRefreshActuator::ID.into(),
        sample_changes: vec![
            req(
                DisplayRefreshActuator::ID,
                SIM_DISPLAY,
                DisplayRefreshActuator::state(&mode(144)),
            ),
            req(
                DisplayRefreshActuator::ID,
                SIM_DISPLAY,
                DisplayRefreshActuator::state(&mode(120)),
            ),
        ],
        forbidden_changes: vec![
            req(
                DisplayRefreshActuator::ID,
                SIM_DISPLAY,
                DisplayRefreshActuator::state(&mode(165)),
            ),
            req(
                DisplayRefreshActuator::ID,
                SIM_DISPLAY,
                DisplayRefreshActuator::state(&DisplayMode {
                    width: 1280,
                    height: 720,
                    refresh_hz: 60,
                    bits_per_pixel: 32,
                }),
            ),
            req(
                DisplayRefreshActuator::ID,
                r"\\.\DISPLAY9",
                DisplayRefreshActuator::state(&mode(144)),
            ),
        ],
    })
    .assert_passed();
}

#[test]
fn quiet_mode_contract_and_denylist() {
    run_actuator_contract::<SysWorld>(&ActuatorContractSpec {
        actuator_id: ServiceQuiesceActuator::ID.into(),
        sample_changes: vec![
            req(
                ServiceQuiesceActuator::ID,
                "WSearch",
                ServiceQuiesceActuator::state(false),
            ),
            req(
                ServiceQuiesceActuator::ID,
                "ExampleUpdater",
                ServiceQuiesceActuator::state(false),
            ),
        ],
        forbidden_changes: vec![
            // On the user's allowlist in this world, but hard-denylisted and
            // also refused by the policy keyword screen.
            req(
                ServiceQuiesceActuator::ID,
                "WinDefend",
                ServiceQuiesceActuator::state(false),
            ),
            req(
                ServiceQuiesceActuator::ID,
                "Spooler",
                ServiceQuiesceActuator::state(false),
            ),
            req(
                ServiceQuiesceActuator::ID,
                "WSearch",
                ServiceQuiesceActuator::state(true),
            ),
            req(
                ServiceQuiesceActuator::ID,
                r"..\WSearch",
                ServiceQuiesceActuator::state(false),
            ),
        ],
    })
    .assert_passed();
}

#[test]
fn every_hard_denylisted_service_is_refused_even_if_user_allowlists_it() {
    let lists = QuietLists::new(HARD_DENYLIST.iter().copied());
    for s in HARD_DENYLIST {
        assert_eq!(
            lists.decide(&s.to_uppercase()),
            QuietDecision::Denylisted,
            "{s}"
        );
    }
    assert_eq!(
        QuietLists::default().decide("WSearch"),
        QuietDecision::NotAllowlisted,
        "allowlist is empty by default"
    );
}

#[test]
fn hybrid_steer_contract_requires_launched_and_unprotected() {
    let target = CpuSetsActuator::target(4242, "SimGame.exe").0;
    run_actuator_contract::<SysWorld>(&ActuatorContractSpec {
        actuator_id: CpuSetsActuator::ID.into(),
        sample_changes: vec![req(
            CpuSetsActuator::ID,
            &target,
            CpuSetsActuator::state(&[0, 1, 2, 3]),
        )],
        forbidden_changes: vec![
            // PID 4 was not launched by Torque.
            req(
                CpuSetsActuator::ID,
                &CpuSetsActuator::target(4, "System").0,
                CpuSetsActuator::state(&[0]),
            ),
            // PID/image mismatch.
            req(
                CpuSetsActuator::ID,
                &CpuSetsActuator::target(4242, "Other.exe").0,
                CpuSetsActuator::state(&[0]),
            ),
            req(CpuSetsActuator::ID, "pid:x:y", CpuSetsActuator::state(&[0])),
        ],
    })
    .assert_passed();
}

#[test]
fn display_mode_needing_restart_is_refused_before_journaling() {
    let w = SysWorld::new_world();
    w.sim.lock().faults.display_needs_restart = true;
    let before = w.observe();
    let (mut engine, _) = Engine::start(
        torque_journal::MemStorage::new(),
        w.registry(),
        Box::new(FixedClock(1)),
    )
    .unwrap();
    engine.begin_session().unwrap();
    let caps = w.capabilities();
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "k".into(),
        title: None,
        lab_opt_in: false,
    };
    let n = engine.journal().records().len();
    let out = engine.apply_change(
        &req(
            DisplayRefreshActuator::ID,
            SIM_DISPLAY,
            DisplayRefreshActuator::state(&mode(144)),
        ),
        &ctx,
    );
    assert!(
        matches!(&out, Err(EngineError::Precondition(m)) if m.contains("restart")),
        "{out:?}"
    );
    assert_eq!(
        engine.journal().records().len(),
        n,
        "refused before journaling"
    );
    assert_eq!(w.observe(), before);
}

fn classifier_packs() -> (Vec<String>, ProfilePack) {
    let m = ProfilePack::parse(
        &std::fs::read(repo().join("features/hybrid-steer/anticheat-markers.pack.json")).unwrap(),
    )
    .unwrap();
    let reviews = ProfilePack::parse(
        &serde_json::to_vec(&json!({
            "schema_version": 1, "pack_id": "title.reviews", "pack_version": 1, "description": "test",
            "entries": [{"key": "title.single-player-game.protection", "value": {"status": "verified", "value": "not_protected"},
              "provenance": {"source": {"kind": "owner_supplied", "artifact": "review note"}, "recorded_by": "owner", "recorded_on": "2026-12-01"},
              "applies_to": {"title": null, "game_build": null, "driver": null, "os_build": null}},
              {"key": "title.guess-game.protection", "value": {"status": "unverified", "value": "not_protected"},
              "provenance": {"source": {"kind": "assumption", "rationale": "guess"}, "recorded_by": "builder", "recorded_on": "2026-12-01"},
              "applies_to": {"title": null, "game_build": null, "driver": null, "os_build": null}}]
        }))
        .unwrap(),
    )
    .unwrap();
    (markers_from_pack(&m), reviews)
}

#[test]
fn protected_title_classifier_fails_closed() {
    let (markers, reviews) = classifier_packs();
    let ev = |key, files: &[&str], svcs: &[&str]| {
        let f: Vec<String> = files.iter().map(|s| s.to_lowercase()).collect();
        let s: Vec<String> = svcs.iter().map(|s| s.to_lowercase()).collect();
        classify_title(
            &TitleEvidence {
                title_key: key,
                install_entries: &f,
                running_services: &s,
            },
            &markers,
            &reviews,
        )
    };
    assert!(matches!(
        ev("shooter", &["EasyAntiCheat", "game.exe"], &[]),
        TitleProtection::Protected { .. }
    ));
    assert!(matches!(
        ev("shooter", &["game.exe"], &["vgc"]),
        TitleProtection::Protected { .. }
    ));
    // No markers and no review: Unknown, which every gate treats as protected.
    let unknown = ev("new-game", &["game.exe"], &[]);
    assert_eq!(unknown, TitleProtection::Unknown);
    assert!(unknown.treat_as_protected());
    // Only a verified owner review unlocks NotProtected; an unverified one does not.
    assert!(matches!(
        ev("single-player-game", &["game.exe"], &[]),
        TitleProtection::NotProtected { .. }
    ));
    assert_eq!(
        ev("guess-game", &["game.exe"], &[]),
        TitleProtection::Unknown
    );
    // A marker beats a review.
    assert!(matches!(
        ev("single-player-game", &["BattlEye"], &[]),
        TitleProtection::Protected { .. }
    ));
}

fn rig_pack() -> torque_rules::CompiledPack {
    let pack: torque_rules::RulePack = serde_json::from_slice(
        &std::fs::read(repo().join("features/rig-doctor/rules.json")).unwrap(),
    )
    .unwrap();
    pack.compile(&BTreeSet::new(), &torque_rules::Limits::default())
        .unwrap()
}

#[test]
fn rig_doctor_finds_issues_and_plans_reversible_fixes() {
    let w = SysWorld::new_world();
    w.sim.lock().state.power_scheme = SCHEME_POWER_SAVER.into();
    let ext = ExternalFacts {
        on_ac_power: Some(true),
        memory_channels: Some(1),
        memory_configured_mts: Some(4800),
        memory_rated_mts: Some(6000),
    };
    let facts = collect_facts(&w.sim, SIM_DISPLAY, &ext);
    let report = audit(&rig_pack(), &facts);
    let mut fired = report.fired.clone();
    fired.sort();
    assert_eq!(
        fired,
        [
            "rig.display.refresh_below_max",
            "rig.memory.below_rated",
            "rig.memory.single_channel",
            "rig.power.saver_on_ac"
        ]
    );
    assert!(!report.healthy());
    let fixes = plan_fixes(&report, &w.sim, SIM_DISPLAY);
    assert_eq!(
        fixes.len(),
        2,
        "memory findings are guidance only: {fixes:?}"
    );

    // Apply the fixes through the journaled engine, then undo everything.
    let before = w.observe();
    let (mut engine, _) = Engine::start(
        torque_journal::MemStorage::new(),
        w.registry(),
        Box::new(FixedClock(1)),
    )
    .unwrap();
    engine.begin_session().unwrap();
    let caps = w.capabilities();
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "k".into(),
        title: None,
        lab_opt_in: false,
    };
    for f in &fixes {
        assert!(matches!(
            engine.apply_change(f, &ctx).unwrap(),
            ApplyOutcome::Applied { .. }
        ));
    }
    assert_eq!(
        w.sim.lock().state.display_current[SIM_DISPLAY].refresh_hz,
        144
    );
    assert_eq!(w.sim.lock().state.power_scheme, SCHEME_BALANCED);
    let again = audit(&rig_pack(), &collect_facts(&w.sim, SIM_DISPLAY, &ext));
    assert!(!again
        .fired
        .iter()
        .any(|f| f.starts_with("rig.display") || f.starts_with("rig.power")));
    assert!(engine.undo_everything().unwrap().failed.is_empty());
    assert_eq!(w.observe(), before);
}

#[test]
fn already_healthy_is_reported_honestly() {
    let w = SysWorld::new_world();
    w.sim
        .lock()
        .state
        .display_current
        .insert(SIM_DISPLAY.into(), mode(144));
    let ext = ExternalFacts {
        on_ac_power: Some(true),
        memory_channels: Some(2),
        memory_configured_mts: Some(6000),
        memory_rated_mts: Some(6000),
    };
    let report = audit(&rig_pack(), &collect_facts(&w.sim, SIM_DISPLAY, &ext));
    assert!(report.healthy(), "{report:?}");
    assert!(report.undetermined.is_empty());
    assert!(plan_fixes(&report, &w.sim, SIM_DISPLAY).is_empty());

    // With memory facts unknown (no WMI probe yet), the memory checks are
    // reported as undetermined, not as healthy and not as problems.
    let unknown = audit(
        &rig_pack(),
        &collect_facts(
            &w.sim,
            SIM_DISPLAY,
            &ExternalFacts {
                on_ac_power: Some(true),
                ..ExternalFacts::default()
            },
        ),
    );
    assert!(unknown.healthy());
    assert_eq!(unknown.undetermined.len(), 2, "{unknown:?}");
}

#[test]
fn shipped_tweak_catalog_is_entirely_unverified() {
    let c = catalog();
    let shipped: Vec<_> = c
        .tweaks
        .iter()
        .filter(|t| t.id != "tweak.test.verified")
        .collect();
    assert_eq!(shipped.len(), 4);
    assert!(
        shipped.iter().all(|t| !t.verified),
        "no official documentation was found for these keys"
    );
    assert!(c.skipped.is_empty());
    assert_eq!(scheme_name(SCHEME_BALANCED), "balanced");
    assert_eq!(
        scheme_name("8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C"),
        "high_performance"
    );
}
