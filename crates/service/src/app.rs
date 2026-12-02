//! Simulator backend (E6 "Simulator mode"): the real engine, actuators,
//! Rig Doctor, A/B Proof and Clean Sweep over simulated platform state and a
//! sandbox directory. Every event is labeled `simulated`. Deterministic:
//! fixed clock, seeded bench, sandbox-relative paths in all output.

use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use torque_actuator::*;
use torque_api::{
    ActuatorPhase, CleanPhase, ErrorCode, Event, ExperimentPhase, Finding, Method, Progress,
    Provenance, Severity,
};
use torque_capability::CapabilityMap;
use torque_cleansweep::allowlist::{Allowlist, CleanRoot};
use torque_cleansweep::paths::SafeRoot;
use torque_cleansweep::quarantine::{QuarantineActuator, QuarantineStore};
use torque_cleansweep::scan::{preview, ExclusiveOpenCheck, ScanLimits};
use torque_hwsim::sim_bench::{BenchModel, SimBench};
use torque_hwsim::sim_platform::{SimPlatform, SimPlatformHandle, SIM_DISPLAY};
use torque_hwsim::SimSystem;
use torque_journal::ledger::build_ledger;
use torque_journal::MemStorage;
use torque_proof::design::*;
use torque_proof::runner::{run_experiment, Bench, RunCapture};
use torque_rules::{CompiledPack, Limits, RulePack};
use torque_system::actuators::{DisplayRefreshActuator, PowerPlanActuator};
use torque_system::rig_doctor::{audit, collect_facts, plan_fixes, ExternalFacts, RigReport};
use torque_system::SharedPlatform;

#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: ErrorCode,
    pub message: String,
}

fn err(code: ErrorCode, m: impl Into<String>) -> RpcError {
    RpcError {
        code,
        message: m.into(),
    }
}

fn engine_err(e: EngineError) -> RpcError {
    match e {
        EngineError::SafeMode => err(ErrorCode::SafeModeActive, e.to_string()),
        EngineError::TierDenied(_) | EngineError::PolicyViolation(_) => {
            err(ErrorCode::TierDenied, e.to_string())
        }
        EngineError::UnknownTxn(_) => err(ErrorCode::InvalidParams, e.to_string()),
        other => err(ErrorCode::InternalError, other.to_string()),
    }
}

const P: Provenance = Provenance::Simulated;

pub struct SimApp {
    sim: SimPlatformHandle,
    caps: CapabilityMap,
    engine: Engine<MemStorage>,
    rig_pack: CompiledPack,
    proposals: BTreeMap<String, ChangeRequest>,
    events: Rc<RefCell<Vec<Event>>>,
    sandbox: PathBuf,
    clean_candidates: BTreeMap<String, (PathBuf, String)>,
    /// Set by the crash-loop breaker (D1.7): every change was undone and
    /// nothing new may be applied until the user re-enables.
    breaker_tripped: bool,
}

impl std::fmt::Debug for SimApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimApp")
            .field("sandbox", &self.sandbox)
            .finish()
    }
}

fn sha_hex(b: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(b))
}

impl SimApp {
    /// `sandbox` is an empty directory owned by the simulator (Clean Sweep
    /// junk and quarantine live there); `rig_rules` is the Rig Doctor pack.
    pub fn new(sandbox: &Path, rig_rules: &str) -> Result<Self, String> {
        let junk = sandbox.join("junk");
        std::fs::create_dir_all(junk.join("logs")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(sandbox.join("store")).map_err(|e| e.to_string())?;
        for (name, body) in [
            ("setup-1.tmp", "a".repeat(4096)),
            ("logs/old.log", "b".repeat(2048)),
            ("crash.dmp", "c".repeat(8192)),
        ] {
            let p = junk.join(name);
            std::fs::write(&p, body).map_err(|e| e.to_string())?;
            let f = std::fs::File::options()
                .write(true)
                .open(&p)
                .map_err(|e| e.to_string())?;
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
                .map_err(|e| e.to_string())?;
        }
        let sandbox = sandbox.canonicalize().map_err(|e| e.to_string())?;
        let sim = SimPlatformHandle::new(SimPlatform::desktop());
        sim.lock().state.power_scheme = torque_system::catalog::SCHEME_POWER_SAVER.into();
        let shared = SharedPlatform::new(Box::new(sim.clone()));
        let mut reg = ActuatorRegistry::new();
        reg.register(Box::new(PowerPlanActuator {
            platform: shared.clone(),
        }))?;
        reg.register(Box::new(DisplayRefreshActuator { platform: shared }))?;
        reg.register(Box::new(QuarantineActuator {
            store: QuarantineStore {
                dir: sandbox.join("store"),
            },
            roots: vec![SafeRoot::new(&sandbox.join("junk")).map_err(|e| e.to_string())?],
            in_use: Arc::new(ExclusiveOpenCheck),
        }))?;
        let (mut engine, _) = Engine::start(
            MemStorage::new(),
            reg,
            Box::new(FixedClock(1_764_633_600_000)),
        )
        .map_err(|e| e.to_string())?;
        engine.begin_session().map_err(|e| e.to_string())?;
        let pack: RulePack = serde_json::from_str(rig_rules).map_err(|e| e.to_string())?;
        let rig_pack = pack
            .compile(&Default::default(), &Limits::default())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            sim,
            caps: SimSystem::preset_single_ccd_amd().capability_map(),
            engine,
            rig_pack,
            proposals: BTreeMap::new(),
            events: Rc::new(RefCell::new(Vec::new())),
            sandbox,
            clean_candidates: BTreeMap::new(),
            breaker_tripped: false,
        })
    }

    pub fn drain_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    fn emit(&self, e: Event) {
        self.events.borrow_mut().push(e);
    }

    fn ctx(&self) -> ActuationContext<'_> {
        ActuationContext {
            capabilities: &self.caps,
            hardware_key: "simulator".into(),
            title: None,
            lab_opt_in: false,
        }
    }

    fn ledger_event(&self, txn_id: u64) {
        if let Some(l) = build_ledger(self.engine.journal().records())
            .into_iter()
            .find(|l| l.txn_id == txn_id)
        {
            self.emit(Event::LedgerEntry {
                txn_id,
                what_key: l.why_key.unwrap_or_default(),
                at_unix_ms: l.status_at,
                undo_token: l.undo_token,
                provenance: P,
            });
        }
    }

    /// Crash-loop breaker tripped: undo everything and refuse new changes.
    pub fn trip_breaker(&mut self) -> Result<(), String> {
        self.breaker_tripped = true;
        self.engine
            .undo_everything()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn breaker_tripped(&self) -> bool {
        self.breaker_tripped
    }

    pub fn call(&mut self, method: Method, params: &Value) -> Result<Value, RpcError> {
        if self.breaker_tripped
            && matches!(
                method,
                Method::ChangeApply | Method::ExperimentRun | Method::CleanQuarantine
            )
        {
            return Err(err(
                ErrorCode::SafeModeActive,
                "optimizations are disabled after repeated failed starts; re-enable them first",
            ));
        }
        match method {
            Method::SessionHello => Err(err(
                ErrorCode::InvalidRequest,
                "hello is handled by the session",
            )),
            Method::ServiceGetState => {
                let st = self.engine.journal().state();
                let e = Event::ServiceState {
                    safe_mode: st.safe_mode,
                    session_open: true,
                    active_txns: st.active.len() as u64,
                    provenance: P,
                };
                self.emit(e.clone());
                serde_json::to_value(e).map_err(|x| err(ErrorCode::InternalError, x.to_string()))
            }
            Method::CapabilitiesGet => serde_json::to_value(&self.caps)
                .map_err(|x| err(ErrorCode::InternalError, x.to_string())),
            Method::LedgerList => {
                serde_json::to_value(build_ledger(self.engine.journal().records()))
                    .map_err(|x| err(ErrorCode::InternalError, x.to_string()))
            }
            Method::EventsSubscribe => Ok(
                json!({"subscribed": true, "delivery": "inline notifications before each response"}),
            ),
            Method::SafeModeExit => {
                self.engine.exit_safe_mode().map_err(engine_err)?;
                Ok(json!({"safe_mode": false}))
            }
            Method::RigScan => self.rig_scan(),
            Method::ChangeApply => self.change_apply(params),
            Method::TxnRevert => self.txn_revert(params),
            Method::UndoEverything => {
                let r = self.engine.undo_everything().map_err(engine_err)?;
                for t in &r.restored {
                    self.emit(Event::Actuator {
                        phase: ActuatorPhase::Reverted,
                        txn_id: *t,
                        actuator_id: String::new(),
                        undo_token: format!("txn:{t}"),
                        provenance: P,
                    });
                    self.ledger_event(*t);
                }
                Ok(json!({"restored": r.restored, "failed": r.failed}))
            }
            Method::ExperimentRun => self.experiment(params),
            Method::CleanPreview => self.clean_preview(),
            Method::CleanQuarantine => self.clean_quarantine(params),
        }
    }

    fn rig_scan(&mut self) -> Result<Value, RpcError> {
        let facts = collect_facts(
            &self.sim,
            SIM_DISPLAY,
            &ExternalFacts {
                on_ac_power: Some(true),
                ..ExternalFacts::default()
            },
        );
        let report = audit(&self.rig_pack, &facts);
        let total = self.rig_pack.pack.rules.len().max(1);
        let mut findings = Vec::new();
        let mut proposals = Vec::new();
        for (i, rule) in self.rig_pack.pack.rules.iter().enumerate() {
            let fraction = Progress::fraction((i + 1) as f64 / total as f64)
                .unwrap_or(Progress::Indeterminate);
            self.emit(Event::ScanProgress {
                phase: format!("check:{}", rule.id),
                progress: fraction,
                provenance: P,
            });
            if !report.fired.contains(&rule.id) {
                continue;
            }
            let single = RigReport {
                fired: vec![rule.id.clone()],
                undetermined: vec![],
                errors: vec![],
                checks_run: 1,
            };
            let fixes = plan_fixes(&single, &self.sim, SIM_DISPLAY);
            let f = Finding {
                id: rule.id.clone(),
                severity: Severity::Advisory,
                why_key: rule.finding.why_key.clone(),
                why_args: Default::default(),
                evidence_refs: rule
                    .finding
                    .evidence
                    .iter()
                    .map(|e| format!("fact:{e}"))
                    .collect(),
                tier: "safe".into(),
                risk_class: if fixes.is_empty() {
                    "R0".into()
                } else {
                    "R2".into()
                },
                reversible: !fixes.is_empty(),
                undo_token: None,
                claims_allowed: vec!["diagnostic_only".into()],
                confidence: None,
                provenance: P,
            };
            self.emit(Event::FindingCreated { finding: f.clone() });
            findings.push(f);
            for fix in fixes {
                let pid = format!("prop-{}", self.proposals.len() + 1);
                proposals.push(json!({"proposal_id": pid, "finding_id": rule.id, "actuator_id": fix.actuator_id, "why_key": fix.why_key}));
                self.proposals.insert(pid, fix);
            }
        }
        Ok(
            json!({"findings": findings, "proposals": proposals, "undetermined": report.undetermined.iter().map(|(r, f)| json!({"rule": r, "unknown_facts": f})).collect::<Vec<_>>(), "healthy": report.healthy()}),
        )
    }

    fn change_apply(&mut self, params: &Value) -> Result<Value, RpcError> {
        let pid = params
            .get("proposal_id")
            .and_then(Value::as_str)
            .ok_or_else(|| err(ErrorCode::InvalidParams, "proposal_id required"))?;
        let req = self
            .proposals
            .get(pid)
            .cloned()
            .ok_or_else(|| err(ErrorCode::InvalidParams, "unknown proposal"))?;
        let caps = self.caps.clone();
        let ctx = ActuationContext {
            capabilities: &caps,
            hardware_key: "simulator".into(),
            title: None,
            lab_opt_in: false,
        };
        match self.engine.apply_change(&req, &ctx).map_err(engine_err)? {
            ApplyOutcome::Applied { txn_id } => {
                for phase in [ActuatorPhase::Applied, ActuatorPhase::Verified] {
                    self.emit(Event::Actuator {
                        phase,
                        txn_id,
                        actuator_id: req.actuator_id.clone(),
                        undo_token: format!("txn:{txn_id}"),
                        provenance: P,
                    });
                }
                self.ledger_event(txn_id);
                Ok(json!({"txn_id": txn_id, "undo_token": format!("txn:{txn_id}")}))
            }
            ApplyOutcome::AlreadyInState => Ok(json!({"already_in_state": true})),
            other => Err(err(ErrorCode::InternalError, format!("{other:?}"))),
        }
    }

    fn txn_revert(&mut self, params: &Value) -> Result<Value, RpcError> {
        let tok = params
            .get("undo_token")
            .and_then(Value::as_str)
            .ok_or_else(|| err(ErrorCode::InvalidParams, "undo_token required"))?;
        let txn: u64 = tok
            .strip_prefix("txn:")
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| err(ErrorCode::InvalidParams, "malformed undo_token"))?;
        let actuator = self
            .engine
            .journal()
            .state()
            .active
            .get(&txn)
            .map(|t| t.begin.actuator_id.clone())
            .unwrap_or_default();
        let r = self.engine.revert_txn(txn).map_err(engine_err)?;
        let restored = r == RevertOutcome::Restored;
        if restored {
            self.emit(Event::Actuator {
                phase: ActuatorPhase::Reverted,
                txn_id: txn,
                actuator_id: actuator.clone(),
                undo_token: tok.into(),
                provenance: P,
            });
            if actuator == QuarantineActuator::ID {
                self.emit(Event::Clean {
                    phase: CleanPhase::Restored,
                    item_count: 1,
                    bytes: 0,
                    provenance: P,
                });
            }
            self.ledger_event(txn);
        }
        Ok(json!({"restored": restored}))
    }

    fn experiment(&mut self, params: &Value) -> Result<Value, RpcError> {
        let effect = params
            .get("simulated_effect")
            .and_then(Value::as_f64)
            .unwrap_or(-0.05);
        if !(-0.5..=0.5).contains(&effect) {
            return Err(err(
                ErrorCode::InvalidParams,
                "simulated_effect must be within ±0.5",
            ));
        }
        let id = format!(
            "exp-{}",
            params.get("seed").and_then(Value::as_u64).unwrap_or(1)
        );
        let design = Design {
            experiment_id: id.clone(),
            feature_id: "sim-tweak".into(),
            scene: "sim-scene".into(),
            primary: Metric::AverageFps,
            guards: vec![GuardMetric {
                metric: Metric::Low1Fps,
                tolerance_percent: 2.0,
            }],
            blocks: 6,
            order: Order::Abba,
            warmup_ms: 300.0,
            run_ms: 3000.0,
            thermal: ThermalGate {
                max_start_c: Some(60.0),
                match_band_c: Some(4.0),
                max_cooldowns: 5,
            },
            low_definition: torque_stats::LowDefinition::MeanOfSlowest,
            bootstrap: torque_stats::BootstrapConfig {
                resamples: 1000,
                ..Default::default()
            },
        };
        self.emit(Event::Experiment {
            phase: ExperimentPhase::RunStarted,
            experiment_id: id.clone(),
            payload: json!({"blocks": design.blocks}),
            provenance: P,
        });
        struct Streaming {
            inner: SimBench,
            events: Rc<RefCell<Vec<Event>>>,
            id: String,
            runs: u32,
        }
        impl Bench for Streaming {
            fn set_arm(&mut self, a: Arm) -> Result<(), String> {
                self.inner.set_arm(a)
            }
            fn temperature_c(&mut self) -> Option<f64> {
                self.inner.temperature_c()
            }
            fn cool_down(&mut self) {
                self.inner.cool_down();
            }
            fn run(&mut self, ms: f64) -> Result<RunCapture, String> {
                let c = self.inner.run(ms)?;
                self.runs += 1;
                self.events.borrow_mut().push(Event::Experiment {
                    phase: ExperimentPhase::Sample,
                    experiment_id: self.id.clone(),
                    payload: json!({"run": self.runs, "frames": c.frames.len(), "treated": self.inner.treated()}),
                    provenance: P,
                });
                Ok(c)
            }
        }
        let mut bench = Streaming {
            inner: SimBench::new(
                BenchModel {
                    treatment_effect: effect,
                    ..BenchModel::default()
                },
                1,
            ),
            events: self.events.clone(),
            id: id.clone(),
            runs: 0,
        };
        let log = run_experiment(&design, &mut bench)
            .map_err(|e| err(ErrorCode::InternalError, e.to_string()))?;
        let mut receipts = vec![torque_proof::analysis::analyse(
            &design,
            &log,
            torque_telemetry::recording::Provenance::Simulated,
        )
        .map_err(|e| err(ErrorCode::InternalError, e))?];
        torque_proof::analysis::finalize(&mut receipts, 0.05)
            .map_err(|e| err(ErrorCode::InternalError, e))?;
        let r = &receipts[0];
        self.emit(Event::Experiment {
            phase: ExperimentPhase::CiUpdated,
            experiment_id: id.clone(),
            payload: json!({"ci": r.primary.result.ci}),
            provenance: P,
        });
        let text = torque_proof::report::render(&torque_proof::report::Report {
            audience: torque_proof::report::Audience::Internal,
            receipts: &receipts,
            stack: None,
            displayed: None,
            image_quality_tradeoffs: vec![],
            claims_allowed: vec![torque_policy::claims::Claim::RenderedFpsMeasured],
        })
        .map_err(|e| err(ErrorCode::InternalError, e.to_string()))?;
        self.emit(Event::Experiment {
            phase: ExperimentPhase::Finished,
            experiment_id: id,
            payload: json!({"verdict": r.verdict}),
            provenance: P,
        });
        Ok(json!({"receipt": r, "report": text}))
    }

    fn clean_preview(&mut self) -> Result<Value, RpcError> {
        let allow = Allowlist {
            roots: vec![CleanRoot {
                id: "clean.root.simulator".into(),
                path: self.sandbox.join("junk"),
                min_age_days: 7,
            }],
            skipped: vec![],
        };
        let r = preview(
            &allow,
            SystemTime::now(),
            &ExclusiveOpenCheck,
            ScanLimits::default(),
        );
        self.clean_candidates.clear();
        let mut items = Vec::new();
        for (i, c) in r.candidates.iter().enumerate() {
            let id = format!("item-{}", i + 1);
            let rel = c
                .path
                .strip_prefix(&self.sandbox)
                .map_or_else(|_| PathBuf::from("?"), Path::to_path_buf);
            let sha = std::fs::read(&c.path)
                .map(|b| sha_hex(&b))
                .map_err(|e| err(ErrorCode::InternalError, e.to_string()))?;
            items.push(json!({"id": id, "path": rel.to_string_lossy().replace('\\', "/"), "bytes": c.size}));
            self.clean_candidates.insert(id, (c.path.clone(), sha));
        }
        self.emit(Event::ScanProgress {
            phase: "clean.preview".into(),
            progress: Progress::Fraction(1.0),
            provenance: P,
        });
        Ok(
            json!({"items": items, "total_bytes": r.total_bytes, "note_key": "clean.space_freed_only_after_purge"}),
        )
    }

    fn clean_quarantine(&mut self, params: &Value) -> Result<Value, RpcError> {
        let ids: Vec<String> = params
            .get("ids")
            .and_then(Value::as_array)
            .ok_or_else(|| err(ErrorCode::InvalidParams, "ids required"))?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let mut tokens = Vec::new();
        let mut bytes = 0u64;
        for id in ids {
            let (path, sha) = self
                .clean_candidates
                .get(&id)
                .cloned()
                .ok_or_else(|| err(ErrorCode::InvalidParams, format!("unknown item {id}")))?;
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let req = ChangeRequest {
                actuator_id: QuarantineActuator::ID.into(),
                target: Target(path.display().to_string()),
                intended: QuarantineActuator::quarantined(&path, &sha),
                why_key: "ledger.clean.quarantine".into(),
            };
            let ctx = self.ctx();
            let caps = ctx.capabilities.clone();
            let ctx = ActuationContext {
                capabilities: &caps,
                ..ctx
            };
            if let ApplyOutcome::Applied { txn_id } =
                self.engine.apply_change(&req, &ctx).map_err(engine_err)?
            {
                tokens.push(format!("txn:{txn_id}"));
                bytes += size;
                self.ledger_event(txn_id);
            }
        }
        self.emit(Event::Clean {
            phase: CleanPhase::Quarantined,
            item_count: tokens.len() as u64,
            bytes,
            provenance: P,
        });
        Ok(json!({"undo_tokens": tokens, "bytes_quarantined": bytes}))
    }
}
