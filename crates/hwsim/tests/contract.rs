//! D3.6 / A11 contract tests for the transaction engine, run against the
//! simulator's toy actuator. Acceptance for P0: apply -> verify -> revert
//! returns an identical simulated state.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;
use serde_json::json;
use std::collections::BTreeSet;
use torque_actuator::*;
use torque_capability::{
    evaluate_gate, Capability, FeatureGateSpec, GateDecision, GpuVendor, HardwareClass,
};
use torque_hwsim::*;
use torque_journal::{MemFault, MemStorage, RecordBody, TxnPhase};

struct Rig {
    sim: SimHandle,
    /// Same simulated disk the engine's journal writes to.
    disk: MemStorage,
    engine: Engine<MemStorage>,
}

fn registry(sim: &SimHandle) -> ActuatorRegistry {
    let mut r = ActuatorRegistry::new();
    r.register(Box::new(SimSettingActuator::new(sim.clone())))
        .unwrap();
    r
}

fn rig_with(system: SimSystem) -> Rig {
    let sim = SimHandle::new(system);
    let disk = MemStorage::new();
    let (mut engine, report) =
        Engine::start(disk.clone(), registry(&sim), Box::new(FixedClock(1))).unwrap();
    assert!(report.crashed_session.is_none());
    engine.begin_session().unwrap();
    Rig { sim, disk, engine }
}

fn rig() -> Rig {
    let mut s = SimSystem::preset_single_ccd_amd();
    s.settings.insert("power/plan".into(), json!("balanced"));
    s.settings.insert("display/refresh_hz".into(), json!(60));
    rig_with(s)
}

fn req(key: &str, value: serde_json::Value) -> ChangeRequest {
    ChangeRequest {
        actuator_id: SimSettingActuator::ID.into(),
        target: Target(key.into()),
        intended: SimSettingActuator::present(value),
        why_key: "test.why".into(),
    }
}

fn ctx_for(sim: &SimHandle) -> (torque_capability::CapabilityMap, String) {
    let s = sim.lock();
    (s.capability_map(), s.hardware_key())
}

fn apply(r: &mut Rig, request: &ChangeRequest) -> Result<ApplyOutcome, EngineError> {
    let (caps, hw) = ctx_for(&r.sim);
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: hw,
        title: None,
        lab_opt_in: false,
    };
    r.engine.apply_change(request, &ctx)
}

/// Simulates process death and a service restart over the same journal bytes.
fn restart(r: Rig) -> (Rig, StartupReport) {
    drop(r.engine);
    let (engine, report) =
        Engine::start(r.disk.clone(), registry(&r.sim), Box::new(FixedClock(2))).unwrap();
    (
        Rig {
            sim: r.sim,
            disk: r.disk,
            engine,
        },
        report,
    )
}

#[test]
fn apply_verify_revert_restores_identical_state() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    let out = apply(&mut r, &req("power/plan", json!("high_performance"))).unwrap();
    let ApplyOutcome::Applied { txn_id } = out else {
        panic!("{out:?}")
    };
    assert_eq!(
        r.sim.lock().settings["power/plan"],
        json!("high_performance")
    );
    assert_eq!(
        r.engine.journal().state().active[&txn_id].phase,
        TxnPhase::Verified
    );
    assert_eq!(
        r.engine.revert_txn(txn_id).unwrap(),
        RevertOutcome::Restored
    );
    assert_eq!(r.sim.snapshot_system(), before);
    assert!(r.engine.journal().state().active.is_empty());
}

#[test]
fn creating_a_new_key_reverts_to_absent() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    apply(&mut r, &req("gpu/new_key", json!(true))).unwrap();
    assert!(r.sim.lock().settings.contains_key("gpu/new_key"));
    let report = r.engine.undo_everything().unwrap();
    assert!(report.failed.is_empty());
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn failed_write_ahead_prevents_apply() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    r.disk.inject(MemFault::FailBeforeWrite);
    let err = apply(&mut r, &req("power/plan", json!("high_performance"))).unwrap_err();
    assert!(matches!(err, EngineError::Journal(_)), "{err:?}");
    assert_eq!(
        r.sim.snapshot_system(),
        before,
        "no change without a durable journal record"
    );
}

#[test]
fn idempotent_apply_journals_nothing() {
    let mut r = rig();
    apply(&mut r, &req("power/plan", json!("high_performance"))).unwrap();
    let n = r.engine.journal().records().len();
    let out = apply(&mut r, &req("power/plan", json!("high_performance"))).unwrap();
    assert_eq!(out, ApplyOutcome::AlreadyInState);
    assert_eq!(r.engine.journal().records().len(), n);
}

#[test]
fn crash_at_every_step_is_reverted_on_restart() {
    for step in [
        Step::BeginJournaled,
        Step::Applied,
        Step::AppliedJournaled,
        Step::Verified,
    ] {
        let mut r = rig();
        let before = r.sim.snapshot_system();
        struct CrashAt(Step);
        impl StepHooks for CrashAt {
            fn at(&mut self, s: Step) -> HookDecision {
                if s == self.0 {
                    HookDecision::Crash
                } else {
                    HookDecision::Continue
                }
            }
        }
        r.engine.set_hooks(Box::new(CrashAt(step)));
        let err = apply(&mut r, &req("power/plan", json!("high_performance"))).unwrap_err();
        assert!(matches!(err, EngineError::SimulatedCrash(s) if s == step));
        let (r, report) = restart(r);
        assert_eq!(report.crashed_session, Some(0), "{step:?}");
        assert!(report.safe_mode);
        let rec = report.recovery.unwrap();
        assert!(rec.failed.is_empty(), "{step:?}: {rec:?}");
        assert_eq!(rec.restored.len(), 1);
        assert_eq!(r.sim.snapshot_system(), before, "{step:?}");
        assert!(r.engine.journal().state().active.is_empty());
    }
}

#[test]
fn power_loss_mid_write_ahead_leaves_state_untouched() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    r.disk.inject(MemFault::TornWrite(40));
    assert!(apply(&mut r, &req("power/plan", json!("x"))).is_err());
    let (r, report) = restart(r);
    assert_eq!(report.journal.torn_tail_bytes_truncated, 40);
    assert_eq!(report.crashed_session, Some(0));
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn second_crash_during_recovery_is_safe() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    apply(&mut r, &req("power/plan", json!("a"))).unwrap();
    apply(&mut r, &req("display/refresh_hz", json!(144))).unwrap();
    // First crash: session left open. On restart, the first recovery journal
    // write is torn by a second power loss, after the sim revert already ran.
    drop(r.engine);
    r.disk.inject(MemFault::TornWrite(10));
    assert!(Engine::start(r.disk.clone(), registry(&r.sim), Box::new(FixedClock(2))).is_err());
    // Third start: that revert was never journaled, so it is replayed (idempotent).
    let (engine, report) =
        Engine::start(r.disk.clone(), registry(&r.sim), Box::new(FixedClock(3))).unwrap();
    assert_eq!(report.journal.torn_tail_bytes_truncated, 10);
    assert!(report.recovery.unwrap().failed.is_empty());
    assert!(engine.journal().state().active.is_empty());
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn reverting_an_older_change_cascades_to_newer_changes_on_the_same_target() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    let ApplyOutcome::Applied { txn_id: first } = apply(&mut r, &req("gpu/a", json!(0))).unwrap()
    else {
        panic!()
    };
    apply(&mut r, &req("gpu/a", json!(-1))).unwrap();
    apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    assert_eq!(r.engine.revert_txn(first).unwrap(), RevertOutcome::Restored);
    // Only power/plan's change remains active.
    assert_eq!(r.engine.journal().state().active.len(), 1);
    assert!(!r.sim.lock().settings.contains_key("gpu/a"));
    r.engine.undo_everything().unwrap();
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn apply_failure_is_reverted() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    r.sim.lock().faults.fail_apply.insert("power/plan".into());
    let out = apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    assert!(matches!(
        out,
        ApplyOutcome::ApplyFailed {
            revert: RevertOutcome::Restored,
            ..
        }
    ));
    r.sim.lock().faults = SimFaults::default();
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn partial_apply_is_reverted() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    r.sim
        .lock()
        .faults
        .apply_then_error
        .insert("power/plan".into());
    let out = apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    assert!(matches!(
        out,
        ApplyOutcome::ApplyFailed {
            revert: RevertOutcome::Restored,
            ..
        }
    ));
    r.sim.lock().faults = SimFaults::default();
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn verify_failure_reverts_and_quarantines() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    r.sim
        .lock()
        .faults
        .silently_wrong_apply
        .insert("power/plan".into());
    let out = apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    let ApplyOutcome::VerifyFailed {
        revert,
        quarantined,
        ..
    } = out
    else {
        panic!("{out:?}")
    };
    assert_eq!(revert, RevertOutcome::Restored);
    r.sim.lock().faults = SimFaults::default();
    assert_eq!(r.sim.snapshot_system(), before);
    let err = apply(&mut r, &req("power/plan", json!("x"))).unwrap_err();
    assert!(matches!(err, EngineError::Quarantined(s) if s == quarantined));
}

#[test]
fn revert_failure_is_reported_and_retryable() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    r.sim.lock().faults.fail_revert.insert("power/plan".into());
    let rep = r.engine.undo_everything().unwrap();
    assert_eq!(rep.failed.len(), 1);
    let st = r.engine.journal().state();
    assert!(matches!(
        st.active.values().next().unwrap().phase,
        TxnPhase::RevertFailed { .. }
    ));
    r.sim.lock().faults = SimFaults::default();
    let rep = r.engine.undo_everything().unwrap();
    assert!(rep.failed.is_empty());
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn unregistered_actuator_during_recovery_is_reported_not_ignored() {
    let mut r = rig();
    apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    drop(r.engine);
    let (_, report) = Engine::start(
        r.disk.clone(),
        ActuatorRegistry::new(),
        Box::new(FixedClock(2)),
    )
    .unwrap();
    let rec = report.recovery.unwrap();
    assert_eq!(rec.failed.len(), 1);
    assert!(rec.failed[0].1.contains("not registered"));
}

#[test]
fn never_list_action_is_refused_by_the_policy_engine_before_journaling() {
    let mut r = rig();
    let before = r.sim.snapshot_system();
    let n = r.engine.journal().records().len();
    for key in [
        "security/realtime_protection",
        "boot/testsigning",
        "update/pause",
    ] {
        let err = apply(&mut r, &req(key, json!(false))).unwrap_err();
        assert!(
            matches!(err, EngineError::PolicyViolation(_)),
            "{key}: {err:?}"
        );
    }
    assert_eq!(r.engine.journal().records().len(), n);
    assert_eq!(r.sim.snapshot_system(), before);
}

#[test]
fn change_without_a_ledger_reason_is_refused() {
    let mut r = rig();
    let mut q = req("power/plan", json!("x"));
    q.why_key = " ".into();
    assert!(matches!(apply(&mut r, &q), Err(EngineError::MissingWhy)));
}

#[test]
fn safe_mode_blocks_changes_until_user_exits() {
    let mut r = rig();
    apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    let (mut r, report) = restart(r);
    assert!(report.safe_mode);
    r.engine.begin_session().unwrap();
    assert!(matches!(
        apply(&mut r, &req("power/plan", json!("y"))),
        Err(EngineError::SafeMode)
    ));
    r.engine.exit_safe_mode().unwrap();
    assert!(matches!(
        apply(&mut r, &req("power/plan", json!("y"))),
        Ok(ApplyOutcome::Applied { .. })
    ));
}

#[test]
fn clean_session_end_needs_no_recovery() {
    let mut r = rig();
    apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    r.engine.end_session().unwrap();
    let (r, report) = restart(r);
    assert_eq!(report.crashed_session, None);
    assert!(!report.safe_mode);
    // The applied change persists across a clean restart (e.g. a Rig Doctor fix).
    assert_eq!(r.sim.lock().settings["power/plan"], json!("x"));
}

/// Test double declaring an arbitrary tier; it contains no injection code.
struct TierProbe {
    tier: Tier,
    requires: Vec<Capability>,
    applied: bool,
}

impl Actuator for TierProbe {
    fn id(&self) -> &'static str {
        "test.tier_probe"
    }
    fn tier(&self) -> Tier {
        self.tier
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        self.requires.clone()
    }
    fn describe(
        &self,
        _: &Target,
        _: &StateSnapshot,
    ) -> Result<torque_policy::ActionDescriptor, ActuatorError> {
        let class = if self.tier == Tier::Overlay {
            torque_policy::ActionClass::OverlayWindow
        } else {
            torque_policy::ActionClass::Simulated {
                key: "probe".into(),
            }
        };
        Ok(torque_policy::ActionDescriptor {
            class,
            reversible: true,
        })
    }
    fn preconditions(
        &self,
        _: &Target,
        _: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn snapshot(&self, _: &Target) -> Result<StateSnapshot, ActuatorError> {
        Ok(StateSnapshot(json!(self.applied)))
    }
    fn apply(&mut self, _: &Target, _: &StateSnapshot) -> Result<(), ActuatorError> {
        self.applied = true;
        Ok(())
    }
    fn revert(&mut self, _: &Target, _: &StateSnapshot) -> Result<(), ActuatorError> {
        self.applied = false;
        Ok(())
    }
}

fn probe_result(
    tier: Tier,
    requires: Vec<Capability>,
    title: Option<TitleContext>,
    lab: bool,
) -> Result<ApplyOutcome, EngineError> {
    let sim = SimHandle::new(SimSystem::preset_single_ccd_amd());
    let mut reg = ActuatorRegistry::new();
    reg.register(Box::new(TierProbe {
        tier,
        requires,
        applied: false,
    }))
    .unwrap();
    let (mut engine, _) = Engine::start(MemStorage::new(), reg, Box::new(FixedClock(1))).unwrap();
    engine.begin_session().unwrap();
    let (caps, hw) = ctx_for(&sim);
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: hw,
        title,
        lab_opt_in: lab,
    };
    engine.apply_change(
        &ChangeRequest {
            actuator_id: "test.tier_probe".into(),
            target: Target("t".into()),
            intended: StateSnapshot(json!(true)),
            why_key: "test.why".into(),
        },
        &ctx,
    )
}

fn title(protection: TitleProtection, opt_in: bool) -> Option<TitleContext> {
    Some(TitleContext {
        title_key: "game".into(),
        protection,
        overlay_opt_in: opt_in,
    })
}

#[test]
fn hook_tier_is_unreachable_for_every_title_state() {
    for t in [
        None,
        title(TitleProtection::Unknown, true),
        title(
            TitleProtection::NotProtected {
                evidence: "e".into(),
            },
            true,
        ),
        title(
            TitleProtection::Protected {
                evidence: "e".into(),
            },
            true,
        ),
    ] {
        let err = probe_result(Tier::Hook, vec![], t, true).unwrap_err();
        assert!(matches!(
            err,
            EngineError::TierDenied(TierDenial::HookTierNotShipped)
        ));
    }
}

#[test]
fn overlay_needs_opt_in_for_protected_and_unknown_titles() {
    for p in [
        TitleProtection::Unknown,
        TitleProtection::Protected {
            evidence: "e".into(),
        },
    ] {
        assert!(matches!(
            probe_result(Tier::Overlay, vec![], title(p.clone(), false), false),
            Err(EngineError::TierDenied(TierDenial::OverlayNeedsOptIn))
        ));
        assert!(probe_result(Tier::Overlay, vec![], title(p, true), false).is_ok());
    }
    let np = TitleProtection::NotProtected {
        evidence: "e".into(),
    };
    assert!(probe_result(Tier::Overlay, vec![], title(np, false), false).is_ok());
}

#[test]
fn lab_tier_is_off_by_default() {
    assert!(matches!(
        probe_result(Tier::Lab, vec![], None, false),
        Err(EngineError::TierDenied(TierDenial::LabNotEnabled))
    ));
    assert!(probe_result(Tier::Lab, vec![], None, true).is_ok());
}

#[test]
fn unmet_capability_blocks_the_change() {
    assert!(matches!(
        probe_result(Tier::Safe, vec![Capability::HybridCpu], None, false),
        Err(EngineError::CapabilitiesUnmet(_))
    ));
}

#[test]
fn capability_presets_and_gate() {
    let amd = SimSystem::preset_single_ccd_amd().capability_map();
    let laptop = SimSystem::preset_hybrid_laptop().capability_map();
    let dual = SimSystem::preset_dual_ccd_stacked_cache().capability_map();
    assert!(amd.check(&Capability::HybridCpu).is_err());
    assert!(laptop.check(&Capability::HybridCpu).is_ok());
    assert!(laptop.check(&Capability::IntegratedGpuPresent).is_ok());
    assert!(dual.check(&Capability::MultiCcdCpu).is_ok());
    assert!(dual.check(&Capability::StackedCacheCpu).is_ok());
    assert!(amd.contains_simulated_facts());
    assert!(laptop
        .hardware_classes()
        .contains(&HardwareClass::HybridGraphics));

    let spec = FeatureGateSpec {
        feature_id: "queue-zero".into(),
        requires: vec![Capability::EtwPresentEvents],
        vendor_sensitive_classes: vec![
            HardwareClass::GpuVendor(GpuVendor::Amd),
            HardwareClass::GpuVendor(GpuVendor::Nvidia),
        ],
        has_advisory_mode: true,
    };
    let none = BTreeSet::new();
    assert!(matches!(
        evaluate_gate(&spec, &amd, &none),
        GateDecision::AdvisoryOnly { .. }
    ));
    let verified: BTreeSet<_> = [(
        "queue-zero".to_owned(),
        HardwareClass::GpuVendor(GpuVendor::Amd),
    )]
    .into();
    assert_eq!(evaluate_gate(&spec, &amd, &verified), GateDecision::Enabled);
    // AMD verification does not carry over to an NVIDIA machine (C5.2).
    assert!(matches!(
        evaluate_gate(&spec, &laptop, &verified),
        GateDecision::AdvisoryOnly { .. }
    ));
    let hybrid_spec = FeatureGateSpec {
        feature_id: "hybrid-steer".into(),
        requires: vec![Capability::HybridCpu],
        vendor_sensitive_classes: vec![HardwareClass::HybridCpu],
        has_advisory_mode: false,
    };
    assert!(matches!(
        evaluate_gate(&hybrid_spec, &amd, &none),
        GateDecision::Disabled { .. }
    ));
    assert!(matches!(
        evaluate_gate(&hybrid_spec, &laptop, &none),
        GateDecision::Disabled { .. }
    ));
}

#[test]
fn unknown_facts_fail_closed() {
    let mut caps = SimSystem::preset_single_ccd_amd().capability_map();
    caps.vrr_capable_display = torque_capability::Fact::unknown("display query failed");
    assert!(matches!(
        caps.check(&Capability::VrrDisplay),
        Err(torque_capability::UnmetReason::Unknown { .. })
    ));
}

#[derive(Debug, Clone)]
enum Act {
    Set(usize, i64),
    RevertNth(usize),
}

proptest! {
    /// Any interleaving of changes and individual reverts, followed by Undo
    /// Everything, restores the exact original simulated state.
    #[test]
    fn undo_everything_restores_original(acts in proptest::collection::vec(
        prop_oneof![
            (0usize..4, -3i64..3).prop_map(|(k, v)| Act::Set(k, v)),
            (0usize..8).prop_map(Act::RevertNth),
        ], 0..40)) {
        let keys = ["power/plan", "display/refresh_hz", "gpu/a", "gpu/b"];
        let mut r = rig();
        let before = r.sim.snapshot_system();
        for a in acts {
            match a {
                Act::Set(k, v) => { apply(&mut r, &req(keys[k], json!(v))).unwrap(); }
                Act::RevertNth(i) => {
                    let ids: Vec<u64> = r.engine.journal().state().active.keys().copied().collect();
                    if !ids.is_empty() {
                        // Reverting an older txn cascades to newer active txns on
                        // the same key (found by this test; see Engine::revert_txn).
                        r.engine.revert_txn(ids[i % ids.len()]).unwrap();
                    }
                }
            }
        }
        let rep = r.engine.undo_everything().unwrap();
        prop_assert!(rep.failed.is_empty());
        prop_assert_eq!(r.sim.snapshot_system(), before);
    }
}

#[test]
fn every_record_kind_used_by_engine_round_trips() {
    let mut r = rig();
    apply(&mut r, &req("power/plan", json!("x"))).unwrap();
    r.engine.end_session().unwrap();
    let kinds: Vec<&'static str> = r
        .engine
        .journal()
        .records()
        .iter()
        .map(|c| match c.body {
            RecordBody::SessionStart { .. } => "start",
            RecordBody::TxnBegin(_) => "begin",
            RecordBody::TxnApplied { .. } => "applied",
            RecordBody::TxnVerified { .. } => "verified",
            RecordBody::SessionEnd { .. } => "end",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["start", "begin", "applied", "verified", "end"]);
}
