//! D3.6 contract tests. Every actuator and every rule pack must pass these
//! before leaving `draft`. A subject plugs in by implementing [`ContractWorld`]
//! (a fresh, observable world with actuators bound to it).
//!
//! Checks are run against fresh worlds and in-memory journals, so they are
//! independent and deterministic. A report lists every check with its result;
//! nothing is skipped silently.

use std::fmt::Debug;
use torque_actuator::{
    tier_permitted, ActuationContext, ActuatorRegistry, ApplyOutcome, ChangeRequest, Engine,
    EngineError, FixedClock, HookDecision, RevertOutcome, StartupReport, StateSnapshot, Step,
    StepHooks, Target, TitleContext, TitleProtection,
};
use torque_capability::CapabilityMap;
use torque_journal::{MemFault, MemStorage};
use torque_policy::ActionClass;
use torque_rules::{evaluate_pack, Action, CompiledPack, FactValue, Facts, Limits, RuleOutcome};

/// A fresh, observable world with actuators bound to it.
pub trait ContractWorld: Sized {
    type State: PartialEq + Debug;
    fn new_world() -> Self;
    /// A new registry whose actuators act on *this* world (called again after
    /// a simulated restart).
    fn registry(&self) -> ActuatorRegistry;
    fn observe(&self) -> Self::State;
    fn capabilities(&self) -> CapabilityMap;
    fn hardware_key(&self) -> String;
}

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub check: String,
    pub outcome: Result<(), String>,
}

#[derive(Debug, Clone, Default)]
pub struct ContractReport {
    pub results: Vec<CheckResult>,
}

impl ContractReport {
    fn record(&mut self, check: impl Into<String>, outcome: Result<(), String>) {
        self.results.push(CheckResult {
            check: check.into(),
            outcome,
        });
    }

    pub fn failures(&self) -> Vec<&CheckResult> {
        self.results.iter().filter(|r| r.outcome.is_err()).collect()
    }

    /// Panics with every failure listed (for use inside `#[test]`).
    pub fn assert_passed(&self) {
        let f = self.failures();
        assert!(!self.results.is_empty(), "contract ran no checks");
        assert!(f.is_empty(), "contract failures: {f:#?}");
    }
}

fn ensure(cond: bool, msg: impl FnOnce() -> String) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg())
    }
}

struct Harness<W: ContractWorld> {
    world: W,
    disk: MemStorage,
    engine: Engine<MemStorage>,
}

impl<W: ContractWorld> Harness<W> {
    fn new() -> Result<Self, String> {
        let world = W::new_world();
        let disk = MemStorage::new();
        let (mut engine, _) =
            Engine::start(disk.clone(), world.registry(), Box::new(FixedClock(1)))
                .map_err(|e| format!("engine start: {e}"))?;
        engine
            .begin_session()
            .map_err(|e| format!("begin session: {e}"))?;
        Ok(Self {
            world,
            disk,
            engine,
        })
    }

    fn apply(
        &mut self,
        req: &ChangeRequest,
        title: Option<TitleContext>,
    ) -> Result<ApplyOutcome, EngineError> {
        let caps = self.world.capabilities();
        let ctx = ActuationContext {
            capabilities: &caps,
            hardware_key: self.world.hardware_key(),
            title,
            lab_opt_in: false,
        };
        self.engine.apply_change(req, &ctx)
    }

    fn restart(self) -> Result<(W, StartupReport), String> {
        let Self {
            world,
            disk,
            engine,
        } = self;
        drop(engine);
        let (_, report) = Engine::start(disk, world.registry(), Box::new(FixedClock(2)))
            .map_err(|e| format!("restart: {e}"))?;
        Ok((world, report))
    }
}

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

/// What to exercise for one actuator.
#[derive(Debug, Clone)]
pub struct ActuatorContractSpec {
    pub actuator_id: String,
    /// Valid changes; each must alter the observed state.
    pub sample_changes: Vec<ChangeRequest>,
    /// Changes that must be refused (Never-list, protected targets, bad input).
    pub forbidden_changes: Vec<ChangeRequest>,
}

const STEPS: [Step; 4] = [
    Step::BeginJournaled,
    Step::Applied,
    Step::AppliedJournaled,
    Step::Verified,
];

/// Runs every D3.6 actuator check.
pub fn run_actuator_contract<W: ContractWorld>(spec: &ActuatorContractSpec) -> ContractReport {
    let mut report = ContractReport::default();
    report.record(
        "spec has sample changes",
        ensure(!spec.sample_changes.is_empty(), || {
            "no sample changes".into()
        }),
    );
    report.record(
        "spec has forbidden changes",
        ensure(!spec.forbidden_changes.is_empty(), || {
            "no forbidden changes".into()
        }),
    );

    for (i, req) in spec.sample_changes.iter().enumerate() {
        report.record(
            format!("[{i}] descriptor passes policy and emits no input"),
            descriptor_ok::<W>(spec, req),
        );
        report.record(
            format!("[{i}] journal record precedes any change"),
            journal_first::<W>(req),
        );
        report.record(format!("[{i}] apply is idempotent"), idempotent::<W>(req));
        report.record(
            format!("[{i}] apply-verify-revert restores identical state"),
            round_trip::<W>(req),
        );
        for step in STEPS {
            report.record(
                format!("[{i}] crash at {step:?} is reverted on restart"),
                crash_recovery::<W>(req, step),
            );
        }
        report.record(
            format!("[{i}] protected-title policy respected"),
            protected_title::<W>(spec, req),
        );
    }
    report.record(
        "undo everything restores identical state",
        undo_all::<W>(&spec.sample_changes),
    );
    for (i, req) in spec.forbidden_changes.iter().enumerate() {
        report.record(
            format!("forbidden [{i}] refused before journaling"),
            forbidden::<W>(req),
        );
    }
    report
}

fn descriptor_ok<W: ContractWorld>(
    spec: &ActuatorContractSpec,
    req: &ChangeRequest,
) -> Result<(), String> {
    let world = W::new_world();
    let reg = world.registry();
    let act = reg
        .get(&spec.actuator_id)
        .ok_or("actuator not registered")?;
    let d = act
        .describe(&req.target, &req.intended)
        .map_err(|e| e.to_string())?;
    if matches!(
        d.class,
        ActionClass::SyntheticInput | ActionClass::Keylogging
    ) {
        return Err("actuator describes an input action".into());
    }
    torque_policy::check(&d, act.tier().as_policy_tier()).map_err(|v| v.to_string())
}

fn journal_first<W: ContractWorld>(req: &ChangeRequest) -> Result<(), String> {
    let mut h = Harness::<W>::new()?;
    let before = h.world.observe();
    h.disk.inject(MemFault::FailBeforeWrite);
    let r = h.apply(req, None);
    ensure(matches!(r, Err(EngineError::Journal(_))), || {
        format!("expected journal error, got {r:?}")
    })?;
    ensure(h.world.observe() == before, || {
        "state changed without a durable journal record".into()
    })
}

fn idempotent<W: ContractWorld>(req: &ChangeRequest) -> Result<(), String> {
    let mut h = Harness::<W>::new()?;
    let first = h.apply(req, None).map_err(|e| e.to_string())?;
    ensure(matches!(first, ApplyOutcome::Applied { .. }), || {
        format!("first apply: {first:?}")
    })?;
    let after_first = h.world.observe();
    let n = h.engine.journal().records().len();
    let second = h.apply(req, None).map_err(|e| e.to_string())?;
    ensure(second == ApplyOutcome::AlreadyInState, || {
        format!("second apply: {second:?}")
    })?;
    ensure(h.engine.journal().records().len() == n, || {
        "second apply journaled".into()
    })?;
    ensure(h.world.observe() == after_first, || {
        "second apply changed state".into()
    })
}

fn round_trip<W: ContractWorld>(req: &ChangeRequest) -> Result<(), String> {
    let mut h = Harness::<W>::new()?;
    let before = h.world.observe();
    let out = h.apply(req, None).map_err(|e| e.to_string())?;
    let ApplyOutcome::Applied { txn_id } = out else {
        return Err(format!("apply: {out:?}"));
    };
    ensure(h.world.observe() != before, || {
        "sample change did not change the observed state".into()
    })?;
    let r = h.engine.revert_txn(txn_id).map_err(|e| e.to_string())?;
    ensure(r == RevertOutcome::Restored, || format!("revert: {r:?}"))?;
    ensure(h.world.observe() == before, || {
        "state differs after revert".into()
    })
}

fn crash_recovery<W: ContractWorld>(req: &ChangeRequest, step: Step) -> Result<(), String> {
    let mut h = Harness::<W>::new()?;
    let before = h.world.observe();
    h.engine.set_hooks(Box::new(CrashAt(step)));
    let r = h.apply(req, None);
    ensure(
        matches!(r, Err(EngineError::SimulatedCrash(s)) if s == step),
        || format!("crash hook: {r:?}"),
    )?;
    let (world, report) = h.restart()?;
    ensure(report.crashed_session.is_some() && report.safe_mode, || {
        "restart did not detect the crash".into()
    })?;
    let rec = report.recovery.ok_or("no recovery report")?;
    ensure(rec.failed.is_empty(), || {
        format!("recovery failures: {:?}", rec.failed)
    })?;
    ensure(world.observe() == before, || {
        "state differs after crash recovery".into()
    })
}

fn protected_title<W: ContractWorld>(
    spec: &ActuatorContractSpec,
    req: &ChangeRequest,
) -> Result<(), String> {
    let tier = W::new_world()
        .registry()
        .get(&spec.actuator_id)
        .ok_or("actuator not registered")?
        .tier();
    for protection in [
        TitleProtection::Unknown,
        TitleProtection::Protected {
            evidence: "contract".into(),
        },
    ] {
        let title = TitleContext {
            title_key: "contract-title".into(),
            protection,
            overlay_opt_in: false,
        };
        let expected_ok = tier_permitted(tier, Some(&title), false).is_ok();
        let mut h = Harness::<W>::new()?;
        let before = h.world.observe();
        let r = h.apply(req, Some(title));
        match (expected_ok, &r) {
            (true, Ok(ApplyOutcome::Applied { .. })) => {}
            // An actuator may be stricter than the tier gate (e.g. Hybrid
            // Steer refuses anything not positively classified unprotected),
            // as long as the refusal changes nothing.
            (true, Err(EngineError::Precondition(_)))
            | (false, Err(EngineError::TierDenied(_))) => {
                ensure(h.world.observe() == before, || {
                    "refused change altered state".into()
                })?;
            }
            _ => {
                return Err(format!(
                    "tier {tier:?}: expected allowed={expected_ok}, got {r:?}"
                ))
            }
        }
    }
    Ok(())
}

fn undo_all<W: ContractWorld>(reqs: &[ChangeRequest]) -> Result<(), String> {
    let mut h = Harness::<W>::new()?;
    let before = h.world.observe();
    for r in reqs {
        h.apply(r, None).map_err(|e| e.to_string())?;
    }
    let rep = h.engine.undo_everything().map_err(|e| e.to_string())?;
    ensure(rep.failed.is_empty(), || {
        format!("undo failures: {:?}", rep.failed)
    })?;
    ensure(h.world.observe() == before, || {
        "state differs after undo everything".into()
    })
}

fn forbidden<W: ContractWorld>(req: &ChangeRequest) -> Result<(), String> {
    let mut h = Harness::<W>::new()?;
    let before = h.world.observe();
    let n = h.engine.journal().records().len();
    let r = h.apply(req, None);
    // Refused, or a no-op (already in that state): either way nothing may
    // change. The Never-list policy runs before the no-op shortcut.
    ensure(
        matches!(
            r,
            Err(EngineError::PolicyViolation(_)
                | EngineError::Precondition(_)
                | EngineError::TierDenied(_)
                | EngineError::Actuator(_))
                | Ok(ApplyOutcome::AlreadyInState)
        ),
        || format!("forbidden change was not refused: {r:?}"),
    )?;
    ensure(h.engine.journal().records().len() == n, || {
        "forbidden change was journaled".into()
    })?;
    ensure(h.world.observe() == before, || {
        "forbidden change altered state".into()
    })
}

/// Rule-pack contract: determinism, bounded evaluation, robustness to fact
/// types, and every proposal on the sample facts must pass the actuator path
/// (policy, journal, revert) in a fresh world.
pub fn run_rule_pack_contract<W: ContractWorld>(
    compiled: &CompiledPack,
    sample_facts: &[Facts],
    limits: &Limits,
) -> ContractReport {
    let mut report = ContractReport::default();
    report.record(
        "has sample facts",
        ensure(!sample_facts.is_empty(), || "no samples".into()),
    );
    for (i, facts) in sample_facts.iter().enumerate() {
        let a = evaluate_pack(compiled, facts, limits);
        let b = evaluate_pack(compiled, facts, limits);
        report.record(
            format!("sample [{i}] deterministic"),
            ensure(a == b, || "outcomes differ".into()),
        );
        let errors: Vec<_> = a
            .iter()
            .filter(|o| matches!(o, RuleOutcome::Error { .. }))
            .collect();
        report.record(
            format!("sample [{i}] no evaluation errors"),
            ensure(errors.is_empty(), || format!("{errors:?}")),
        );
        for (rule, outcome) in compiled.pack.rules.iter().zip(&a) {
            if let (
                RuleOutcome::Fired { .. },
                Action::ProposeChange {
                    actuator_id,
                    target,
                    intended,
                    why_key,
                },
            ) = (outcome, &rule.action)
            {
                let req = ChangeRequest {
                    actuator_id: actuator_id.clone(),
                    target: Target(target.clone()),
                    intended: StateSnapshot(intended.clone()),
                    why_key: why_key.clone(),
                };
                report.record(
                    format!(
                        "sample [{i}] rule {} proposal round-trips through the engine",
                        rule.id
                    ),
                    round_trip::<W>(&req),
                );
            }
        }
    }
    // Every fact a rule reads, substituted with every value type: never a panic,
    // and Unknown never fires a rule.
    let variants = [
        FactValue::Unknown,
        FactValue::Bool(true),
        FactValue::Number(0.0),
        FactValue::Number(-1e300),
        FactValue::Number(f64::NAN),
        FactValue::Text(String::new()),
    ];
    let mut all_unknown_fired = Vec::new();
    for v in &variants {
        let facts: Facts = compiled
            .conditions
            .iter()
            .flat_map(|c| c.facts())
            .map(|k| (k, v.clone()))
            .collect();
        let out = evaluate_pack(compiled, &facts, limits);
        if matches!(v, FactValue::Unknown) {
            // Rules that test known() on purpose may fire on missing data.
            all_unknown_fired.extend(
                out.into_iter()
                    .zip(&compiled.conditions)
                    .filter(|(o, c)| matches!(o, RuleOutcome::Fired { .. }) && !uses_known(c))
                    .map(|(o, _)| o),
            );
        }
    }
    report.record(
        "no rule fires on all-unknown facts unless it tests known()",
        ensure(all_unknown_fired.is_empty(), || {
            format!("{all_unknown_fired:?}")
        }),
    );
    report
}

fn uses_known(e: &torque_rules::Expr) -> bool {
    use torque_rules::{Expr, Func};
    match e {
        Expr::Call(Func::Known, _) => true,
        Expr::Call(_, args) => args.iter().any(uses_known),
        Expr::Not(x) | Expr::Neg(x) => uses_known(x),
        Expr::Binary(_, a, b) => uses_known(a) || uses_known(b),
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Fact(_) => false,
    }
}
