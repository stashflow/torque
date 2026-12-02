//! P10 acceptance: every actuator passes the D3.6 contract; Never-list and
//! protected-title policies hold; every shipped rule pack passes the rule
//! contract.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use torque_actuator::*;
use torque_capability::CapabilityMap;
use torque_contract::*;
use torque_hwsim::sim_platform::*;
use torque_hwsim::SimSystem;
use torque_rules::{FactValue, Facts, Limits, RulePack};
use torque_system::actuators::*;
use torque_system::catalog::*;
use torque_system::playlists::*;
use torque_system::quiet::QuietLists;
use torque_system::*;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run_key(name: &str) -> RegKey {
    RegKey {
        hive: Hive::CurrentUser,
        path: RUN_KEY_PATH.into(),
        value_name: name.into(),
    }
}

struct HkWorld {
    sim: SimPlatformHandle,
}

impl ContractWorld for HkWorld {
    type State = SimPlatform;
    fn new_world() -> Self {
        let mut p = SimPlatform::desktop();
        p.state.registry.insert(
            run_key("ExampleUpdater"),
            RegValue::String(r#""C:\Apps\upd.exe" /bg"#.into()),
        );
        p.state.registry.insert(
            run_key("SecurityHealth"),
            RegValue::String(r"C:\Windows\system32\SecurityHealthSystray.exe".into()),
        );
        Self {
            sim: SimPlatformHandle::new(p),
        }
    }
    fn registry(&self) -> ActuatorRegistry {
        let shared = SharedPlatform::new(Box::new(self.sim.clone()));
        let mut r = ActuatorRegistry::new();
        r.register(Box::new(StartupEntryActuator {
            platform: shared.clone(),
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
            lists: Arc::new(Mutex::new(QuietLists::new(["WSearch"]))),
        }))
        .unwrap();
        r.register(Box::new(CpuSetsActuator {
            platform: shared,
            launched: Arc::new(Mutex::new([4242].into())),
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
        "hk".into()
    }
}

fn disable(name: &str, hive: Hive) -> ChangeRequest {
    ChangeRequest {
        actuator_id: StartupEntryActuator::ID.into(),
        target: StartupEntryActuator::target(hive, name),
        intended: RegistryValueActuator::encode(None),
        why_key: "ledger.startup.disable".into(),
    }
}

#[test]
fn startup_steward_contract() {
    let run_once = RegKey {
        hive: Hive::CurrentUser,
        path: r"Software\Microsoft\Windows\CurrentVersion\RunOnce".into(),
        value_name: "ExampleUpdater".into(),
    };
    run_actuator_contract::<HkWorld>(&ActuatorContractSpec {
        actuator_id: StartupEntryActuator::ID.into(),
        sample_changes: vec![disable("ExampleUpdater", Hive::CurrentUser)],
        forbidden_changes: vec![
            disable("SecurityHealth", Hive::CurrentUser),
            ChangeRequest {
                target: Target(run_once.to_target()),
                ..disable("ExampleUpdater", Hive::CurrentUser)
            },
            ChangeRequest {
                intended: RegistryValueActuator::encode(Some(&RegValue::String("evil.exe".into()))),
                ..disable("ExampleUpdater", Hive::CurrentUser)
            },
        ],
    })
    .assert_passed();
}

fn ctx_for(w: &HkWorld, title: Option<TitleContext>) -> (CapabilityMap, Option<TitleContext>) {
    (w.capabilities(), title)
}

fn engine(w: &HkWorld) -> Engine<torque_journal::MemStorage> {
    let (mut e, _) = Engine::start(
        torque_journal::MemStorage::new(),
        w.registry(),
        Box::new(FixedClock(1)),
    )
    .unwrap();
    e.begin_session().unwrap();
    e
}

fn quiet_playlist() -> Playlist {
    Playlist {
        id: "quiet".into(),
        name_key: "playlist.quiet".into(),
        changes: vec![
            ChangeRequest {
                actuator_id: PowerPlanActuator::ID.into(),
                target: Target("active".into()),
                intended: PowerPlanActuator::state(SCHEME_HIGH_PERFORMANCE),
                why_key: "ledger.playlist.quiet".into(),
            },
            ChangeRequest {
                actuator_id: ServiceQuiesceActuator::ID.into(),
                target: Target("WSearch".into()),
                intended: ServiceQuiesceActuator::state(false),
                why_key: "ledger.playlist.quiet".into(),
            },
        ],
    }
}

#[test]
fn disabling_a_missing_entry_is_a_harmless_no_op() {
    let w = HkWorld::new_world();
    let mut e = engine(&w);
    let caps = w.capabilities();
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "hk".into(),
        title: None,
        lab_opt_in: false,
    };
    let n = e.journal().records().len();
    assert_eq!(
        e.apply_change(&disable("DoesNotExist", Hive::CurrentUser), &ctx)
            .unwrap(),
        ApplyOutcome::AlreadyInState
    );
    assert_eq!(e.journal().records().len(), n);
}

#[test]
fn playlist_start_stop_restores_identical_state() {
    let w = HkWorld::new_world();
    let before = w.observe();
    let mut e = engine(&w);
    let (caps, title) = ctx_for(&w, None);
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "hk".into(),
        title,
        lab_opt_in: false,
    };
    let active = start(&mut e, &quiet_playlist(), &ctx).unwrap();
    assert_eq!(active.txns.len(), 2);
    assert_ne!(w.observe(), before);
    assert!(stop(&mut e, active).unwrap().is_empty());
    assert_eq!(w.observe(), before);
}

#[test]
fn playlist_is_atomic_on_never_list_or_protected_title_refusals() {
    // A Never-list item (security startup entry) in the stack: everything rolls back.
    let w = HkWorld::new_world();
    let before = w.observe();
    let mut e = engine(&w);
    let (caps, _) = ctx_for(&w, None);
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "hk".into(),
        title: None,
        lab_opt_in: false,
    };
    let mut p = quiet_playlist();
    p.changes.push(disable("SecurityHealth", Hive::CurrentUser));
    let err = start(&mut e, &p, &ctx).unwrap_err();
    assert_eq!(err.failed_index, 2);
    assert!(err.error.contains("policy"), "{}", err.error);
    assert_eq!(err.rolled_back.len(), 2);
    assert!(err.rollback_failures.is_empty());
    assert_eq!(w.observe(), before);

    // Hybrid Steer in a protected title context: refused, rolled back.
    let protected = TitleContext {
        title_key: "shooter".into(),
        protection: TitleProtection::Protected {
            evidence: "test".into(),
        },
        overlay_opt_in: false,
    };
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "hk".into(),
        title: Some(protected),
        lab_opt_in: false,
    };
    let mut p = quiet_playlist();
    p.changes.push(ChangeRequest {
        actuator_id: CpuSetsActuator::ID.into(),
        target: CpuSetsActuator::target(4242, "SimGame.exe"),
        intended: CpuSetsActuator::state(&[0, 1]),
        why_key: "ledger.playlist.steer".into(),
    });
    let err = start(&mut e, &p, &ctx).unwrap_err();
    assert!(err.error.contains("protected"), "{}", err.error);
    assert_eq!(w.observe(), before);
}

#[test]
fn every_shipped_rule_pack_passes_the_rule_contract() {
    let mut checked = BTreeSet::new();
    for entry in std::fs::read_dir(repo().join("features"))
        .unwrap()
        .flatten()
    {
        let rules = entry.path().join("rules.json");
        if !rules.is_file() {
            continue;
        }
        let pack: RulePack = serde_json::from_slice(&std::fs::read(&rules).unwrap()).unwrap();
        let known: BTreeSet<String> = ["sim.setting".to_owned()].into();
        let compiled = pack.compile(&known, &Limits::default()).unwrap();
        // Sample facts: every referenced fact unknown (no probes yet), then a
        // "typical" set that fires nothing harmful but exercises numbers/bools.
        let unknown: Facts = compiled
            .conditions
            .iter()
            .flat_map(|c| c.facts())
            .map(|k| (k, FactValue::Unknown))
            .collect();
        let typical: Facts = compiled
            .conditions
            .iter()
            .flat_map(|c| c.facts())
            .map(|k| {
                let v = if k.contains("scheme") {
                    FactValue::Text("balanced".into())
                } else if k.ends_with("on_ac") || k.contains("enabled") || k.contains("supported") {
                    FactValue::Bool(true)
                } else if k.contains("disabled")
                    || k.contains("pending")
                    || k.contains("throttling")
                    || k.contains("rotational")
                    || k.contains("overlaps")
                {
                    FactValue::Bool(false)
                } else {
                    FactValue::Number(100.0)
                };
                (k, v)
            })
            .collect();
        run_rule_pack_contract::<torque_hwsim_world::W>(
            &compiled,
            &[unknown, typical],
            &Limits::default(),
        )
        .assert_passed();
        checked.insert(entry.file_name().to_string_lossy().into_owned());
    }
    assert!(checked.len() >= 9, "{checked:?}");
}

/// The rule contract only routes proposals through the engine; these packs
/// only advise, so a minimal sim world suffices.
mod torque_hwsim_world {
    use super::*;
    pub struct W(torque_hwsim::SimHandle);
    impl ContractWorld for W {
        type State = SimSystem;
        fn new_world() -> Self {
            W(torque_hwsim::SimHandle::new(
                SimSystem::preset_single_ccd_amd(),
            ))
        }
        fn registry(&self) -> ActuatorRegistry {
            let mut r = ActuatorRegistry::new();
            r.register(Box::new(torque_hwsim::SimSettingActuator::new(
                self.0.clone(),
            )))
            .unwrap();
            r
        }
        fn observe(&self) -> SimSystem {
            self.0.snapshot_system()
        }
        fn capabilities(&self) -> CapabilityMap {
            self.0.lock().capability_map()
        }
        fn hardware_key(&self) -> String {
            "sim".into()
        }
    }
}
