use crate::tier::{tier_permitted, TierDenial};
use crate::{
    ActuationContext, ActuatorError, ActuatorRegistry, ChangeRequest, StateSnapshot, Target,
};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use torque_capability::Unmet;
use torque_journal::{
    ActiveTxn, Journal, JournalError, OpenReport, QuarantineScope, RecordBody, RecoveryPlan,
    SessionId, Storage, TxnBegin, TxnId, UnixMillis,
};

pub trait Clock {
    fn now(&self) -> UnixMillis;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> UnixMillis {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub UnixMillis);

impl Clock for FixedClock {
    fn now(&self) -> UnixMillis {
        self.0
    }
}

/// Points in the apply protocol where a test can inject a process crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    BeginJournaled,
    Applied,
    AppliedJournaled,
    Verified,
}

/// What a [`StepHooks`] implementation tells the engine to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookDecision {
    Continue,
    /// Stop as if the process died: no further journal writes or actuator calls.
    Crash,
}

/// Test seam for crash injection; production uses [`NoHooks`].
pub trait StepHooks {
    fn at(&mut self, step: Step) -> HookDecision;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoHooks;

impl StepHooks for NoHooks {
    fn at(&mut self, _step: Step) -> HookDecision {
        HookDecision::Continue
    }
}

#[derive(Debug, Error)]
pub enum EngineError {
    #[error(transparent)]
    Journal(#[from] JournalError),
    #[error("no actuator registered with id {0}")]
    UnknownActuator(String),
    #[error("tier denied: {0}")]
    TierDenied(TierDenial),
    #[error("required capabilities unmet: {0:?}")]
    CapabilitiesUnmet(Vec<Unmet>),
    #[error("refused by the Do-No-Harm policy: {0}")]
    PolicyViolation(torque_policy::Violation),
    #[error("change request has no why_key for the Change Ledger")]
    MissingWhy,
    #[error("precondition failed: {0}")]
    Precondition(String),
    #[error("Safe Mode is active; optimizations are disabled until the user re-enables them")]
    SafeMode,
    #[error("actuator is quarantined for this scope: {0:?}")]
    Quarantined(QuarantineScope),
    #[error("no open session")]
    NoSession,
    #[error("a session is already open")]
    SessionAlreadyOpen,
    #[error("actuator failed before any change was journaled: {0}")]
    Actuator(ActuatorError),
    #[error("no active transaction with id {0}")]
    UnknownTxn(TxnId),
    #[error("simulated crash at {0:?}")]
    SimulatedCrash(Step),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ApplyOutcome {
    /// Target already had the intended state; nothing was journaled or changed.
    AlreadyInState,
    Applied {
        txn_id: TxnId,
    },
    /// apply() errored; prior state restored (or the revert failure recorded).
    ApplyFailed {
        txn_id: TxnId,
        error: ActuatorError,
        revert: RevertOutcome,
    },
    /// verify() failed; reverted and quarantined for this scope.
    VerifyFailed {
        txn_id: TxnId,
        revert: RevertOutcome,
        quarantined: QuarantineScope,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RevertOutcome {
    /// prior_state restored and confirmed by read-back.
    Restored,
    /// Revert failed; the transaction stays active and needs manual action.
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct UndoReport {
    pub restored: Vec<TxnId>,
    /// Items that could not be reverted, with the error, for manual instructions.
    pub failed: Vec<(TxnId, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartupReport {
    pub journal: OpenReport,
    pub crashed_session: Option<SessionId>,
    pub recovery: Option<UndoReport>,
    pub safe_mode: bool,
    /// Irreversible operations interrupted by a crash (id, description); the
    /// caller must re-check their effect. They are closed as "interrupted".
    pub interrupted_irreversible: Vec<(u64, String)>,
}

/// Owns the journal and actuators; the only path by which state changes.
pub struct Engine<S: Storage> {
    journal: Journal<S>,
    registry: ActuatorRegistry,
    clock: Box<dyn Clock>,
    hooks: Box<dyn StepHooks>,
    session: Option<SessionId>,
}

impl<S: Storage> std::fmt::Debug for Engine<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("records", &self.journal.records().len())
            .field("session", &self.session)
            .field("registry", &self.registry)
            .finish()
    }
}

impl<S: Storage> Engine<S> {
    /// Opens the journal and performs crash recovery (A6.3) if the previous
    /// session never ended. Does not open a new session.
    pub fn start(
        storage: S,
        registry: ActuatorRegistry,
        clock: Box<dyn Clock>,
    ) -> Result<(Self, StartupReport), EngineError> {
        let (journal, open_report) = Journal::open(storage)?;
        let mut engine = Self {
            journal,
            registry,
            clock,
            hooks: Box::new(NoHooks),
            session: None,
        };
        let plan = RecoveryPlan::from_state(&engine.journal.state());
        let mut recovery = None;
        if let Some(sid) = plan.crashed_session {
            let mut report = UndoReport {
                restored: Vec::new(),
                failed: Vec::new(),
            };
            for txn in &plan.revert {
                match engine.revert_active(txn, "crash recovery")? {
                    RevertOutcome::Restored => report.restored.push(txn.begin.txn_id),
                    RevertOutcome::Failed { error } => {
                        report.failed.push((txn.begin.txn_id, error));
                    }
                }
            }
            let at = engine.clock.now();
            engine.journal.append(RecordBody::SafeModeEntered {
                reason: format!("session {sid} ended without session_end"),
                at,
            })?;
            engine.journal.append(RecordBody::SessionEnd {
                session_id: sid,
                at,
            })?;
            recovery = Some(report);
        }
        let pending: Vec<(u64, String)> = engine
            .journal
            .state()
            .pending_irreversible
            .into_iter()
            .collect();
        for (op_id, _) in &pending {
            let at = engine.clock.now();
            engine.journal.append(RecordBody::IrreversibleEnd {
                op_id: *op_id,
                outcome: "interrupted".into(),
                at,
            })?;
        }
        let safe_mode = engine.journal.state().safe_mode;
        Ok((
            engine,
            StartupReport {
                journal: open_report,
                crashed_session: plan.crashed_session,
                recovery,
                safe_mode,
                interrupted_irreversible: pending,
            },
        ))
    }

    pub fn set_hooks(&mut self, hooks: Box<dyn StepHooks>) {
        self.hooks = hooks;
    }

    pub fn journal(&self) -> &Journal<S> {
        &self.journal
    }

    pub fn registry(&self) -> &ActuatorRegistry {
        &self.registry
    }

    pub fn into_parts(self) -> (Journal<S>, ActuatorRegistry) {
        (self.journal, self.registry)
    }

    pub fn begin_session(&mut self) -> Result<SessionId, EngineError> {
        if self.session.is_some() {
            return Err(EngineError::SessionAlreadyOpen);
        }
        let sid = self.journal.state().next_session_id;
        let at = self.clock.now();
        self.journal.append(RecordBody::SessionStart {
            session_id: sid,
            at,
        })?;
        self.session = Some(sid);
        Ok(sid)
    }

    pub fn end_session(&mut self) -> Result<(), EngineError> {
        let sid = self.session.take().ok_or(EngineError::NoSession)?;
        let at = self.clock.now();
        self.journal.append(RecordBody::SessionEnd {
            session_id: sid,
            at,
        })?;
        Ok(())
    }

    /// User re-enables optimizations after Safe Mode (A6.4).
    pub fn exit_safe_mode(&mut self) -> Result<(), EngineError> {
        if self.journal.state().safe_mode {
            let at = self.clock.now();
            self.journal.append(RecordBody::SafeModeExited { at })?;
        }
        Ok(())
    }

    fn crash_point(&mut self, step: Step) -> Result<(), EngineError> {
        match self.hooks.at(step) {
            HookDecision::Continue => Ok(()),
            HookDecision::Crash => Err(EngineError::SimulatedCrash(step)),
        }
    }

    pub fn apply_change(
        &mut self,
        req: &ChangeRequest,
        ctx: &ActuationContext<'_>,
    ) -> Result<ApplyOutcome, EngineError> {
        let session_id = self.session.ok_or(EngineError::NoSession)?;
        let state = self.journal.state();
        if state.safe_mode {
            return Err(EngineError::SafeMode);
        }
        let actuator = self
            .registry
            .get(&req.actuator_id)
            .ok_or_else(|| EngineError::UnknownActuator(req.actuator_id.clone()))?;
        tier_permitted(actuator.tier(), ctx.title.as_ref(), ctx.lab_opt_in)
            .map_err(EngineError::TierDenied)?;
        let unmet = ctx.capabilities.unmet(&actuator.required_capabilities());
        if !unmet.is_empty() {
            return Err(EngineError::CapabilitiesUnmet(unmet));
        }
        let scope = QuarantineScope {
            actuator_id: req.actuator_id.clone(),
            hardware_key: ctx.hardware_key.clone(),
            title_key: ctx.title.as_ref().map(|t| t.title_key.clone()),
        };
        if state.quarantined.contains(&scope) {
            return Err(EngineError::Quarantined(scope));
        }
        if req.why_key.trim().is_empty() {
            return Err(EngineError::MissingWhy);
        }
        let description = actuator
            .describe(&req.target, &req.intended)
            .map_err(EngineError::Actuator)?;
        torque_policy::check(&description, actuator.tier().as_policy_tier())
            .map_err(EngineError::PolicyViolation)?;
        // Already in the intended state: nothing changes, so actuator
        // preconditions (which validate a change) do not apply. Policy and
        // tier checks above still ran.
        let prior = actuator
            .snapshot(&req.target)
            .map_err(EngineError::Actuator)?;
        if prior == req.intended {
            return Ok(ApplyOutcome::AlreadyInState);
        }
        actuator
            .preconditions(&req.target, &req.intended, ctx)
            .map_err(EngineError::Precondition)?;
        let verifier = actuator.verifier().to_owned();

        // A6.1: durable write-ahead record before any change.
        let txn_id = state.next_txn_id;
        let begin = TxnBegin {
            txn_id,
            session_id,
            actuator_id: req.actuator_id.clone(),
            target: req.target.0.clone(),
            prior_state: prior.0.clone(),
            intended_state: req.intended.0.clone(),
            verifier,
            created_at: self.clock.now(),
            why_key: Some(req.why_key.clone()),
        };
        self.journal.append(RecordBody::TxnBegin(begin.clone()))?;
        self.crash_point(Step::BeginJournaled)?;

        let applied = self
            .registry
            .get_mut(&req.actuator_id)
            .ok_or_else(|| EngineError::UnknownActuator(req.actuator_id.clone()))?
            .apply(&req.target, &req.intended);
        self.crash_point(Step::Applied)?;
        let active = ActiveTxn {
            begin_seq: 0,
            begin,
            phase: torque_journal::TxnPhase::Begun,
        };
        if let Err(error) = applied {
            let revert = self.revert_active(&active, "apply failed")?;
            return Ok(ApplyOutcome::ApplyFailed {
                txn_id,
                error,
                revert,
            });
        }
        let at = self.clock.now();
        self.journal.append(RecordBody::TxnApplied { txn_id, at })?;
        self.crash_point(Step::AppliedJournaled)?;

        let verified = self
            .registry
            .get(&req.actuator_id)
            .ok_or_else(|| EngineError::UnknownActuator(req.actuator_id.clone()))?
            .verify(&req.target, &req.intended);
        self.crash_point(Step::Verified)?;
        let (ok, detail) = match verified {
            Ok(true) => (true, String::new()),
            Ok(false) => (false, "read-back differs from intended state".to_owned()),
            Err(e) => (false, format!("verify errored: {e}")),
        };
        let at = self.clock.now();
        self.journal.append(RecordBody::TxnVerified {
            txn_id,
            ok,
            detail: detail.clone(),
            at,
        })?;
        if ok {
            return Ok(ApplyOutcome::Applied { txn_id });
        }
        let revert = self.revert_active(&active, "verify failed")?;
        self.journal.append(RecordBody::Quarantined {
            scope: scope.clone(),
            reason: detail,
            at: self.clock.now(),
        })?;
        Ok(ApplyOutcome::VerifyFailed {
            txn_id,
            revert,
            quarantined: scope,
        })
    }

    /// Restores `prior_state` and confirms it by read-back (A6.5).
    fn revert_active(
        &mut self,
        txn: &ActiveTxn,
        reason: &str,
    ) -> Result<RevertOutcome, EngineError> {
        let txn_id = txn.begin.txn_id;
        let target = Target(txn.begin.target.clone());
        let prior = StateSnapshot(txn.begin.prior_state.clone());
        let outcome = match self.registry.get_mut(&txn.begin.actuator_id) {
            None => RevertOutcome::Failed {
                error: format!("actuator {} is not registered", txn.begin.actuator_id),
            },
            Some(act) => match act.revert(&target, &prior) {
                Err(e) => RevertOutcome::Failed {
                    error: e.to_string(),
                },
                Ok(()) => match act.snapshot(&target) {
                    Ok(now) if now == prior => RevertOutcome::Restored,
                    Ok(_) => RevertOutcome::Failed {
                        error: "read-back after revert differs from prior state".into(),
                    },
                    Err(e) => RevertOutcome::Failed {
                        error: format!("read-back after revert failed: {e}"),
                    },
                },
            },
        };
        let at = self.clock.now();
        match &outcome {
            RevertOutcome::Restored => self.journal.append(RecordBody::TxnReverted {
                txn_id,
                reason: reason.to_owned(),
                at,
            })?,
            RevertOutcome::Failed { error } => {
                self.journal.append(RecordBody::TxnRevertFailed {
                    txn_id,
                    error: error.clone(),
                    at,
                })?
            }
        };
        Ok(outcome)
    }

    /// Performs an operation that cannot be undone (Clean Sweep purge only).
    /// The policy engine must accept the descriptor; an intent record is
    /// durable before `op` runs and the outcome is journaled after.
    pub fn irreversible(
        &mut self,
        descriptor: &torque_policy::ActionDescriptor,
        tier: crate::Tier,
        description: &str,
        op: impl FnOnce() -> Result<(), String>,
    ) -> Result<u64, EngineError> {
        self.session.ok_or(EngineError::NoSession)?;
        if self.journal.state().safe_mode {
            return Err(EngineError::SafeMode);
        }
        torque_policy::check(descriptor, tier.as_policy_tier())
            .map_err(EngineError::PolicyViolation)?;
        let op_id = self.journal.state().next_irreversible_id;
        let at = self.clock.now();
        self.journal.append(RecordBody::IrreversibleBegin {
            op_id,
            description: description.to_owned(),
            at,
        })?;
        let outcome = match op() {
            Ok(()) => "done".to_owned(),
            Err(e) => format!("failed: {e}"),
        };
        let failed = outcome != "done";
        let at = self.clock.now();
        self.journal.append(RecordBody::IrreversibleEnd {
            op_id,
            outcome: outcome.clone(),
            at,
        })?;
        if failed {
            return Err(EngineError::Precondition(outcome));
        }
        Ok(op_id)
    }

    /// Makes an active transaction permanent through an irreversible
    /// operation (Clean Sweep purge of a quarantined item). The transaction
    /// is finalized only if the operation succeeds.
    pub fn finalize_irreversibly(
        &mut self,
        txn_id: TxnId,
        descriptor: &torque_policy::ActionDescriptor,
        tier: crate::Tier,
        description: &str,
        op: impl FnOnce() -> Result<(), String>,
    ) -> Result<u64, EngineError> {
        if !self.journal.state().active.contains_key(&txn_id) {
            return Err(EngineError::UnknownTxn(txn_id));
        }
        let op_id = self.irreversible(descriptor, tier, description, op)?;
        let at = self.clock.now();
        self.journal.append(RecordBody::TxnFinalized {
            txn_id,
            reason: description.to_owned(),
            at,
        })?;
        Ok(op_id)
    }

    /// Reverts one active transaction. Newer active transactions on the same
    /// actuator and target are reverted first (newest first): their recorded
    /// prior states assume this change is in place, so undoing only the older
    /// one would let a later revert resurrect it. Stops at the first failure.
    pub fn revert_txn(&mut self, txn_id: TxnId) -> Result<RevertOutcome, EngineError> {
        let state = self.journal.state();
        let txn = state
            .active
            .get(&txn_id)
            .ok_or(EngineError::UnknownTxn(txn_id))?
            .clone();
        let mut chain: Vec<ActiveTxn> = state
            .active
            .values()
            .filter(|t| {
                t.begin.actuator_id == txn.begin.actuator_id
                    && t.begin.target == txn.begin.target
                    && t.begin_seq >= txn.begin_seq
            })
            .cloned()
            .collect();
        chain.sort_by_key(|t| std::cmp::Reverse(t.begin_seq));
        for t in &chain {
            let reason = if t.begin.txn_id == txn_id {
                "user revert"
            } else {
                "superseded by revert of an earlier change"
            };
            if let RevertOutcome::Failed { error } = self.revert_active(t, reason)? {
                return Ok(RevertOutcome::Failed {
                    error: format!("txn {}: {error}", t.begin.txn_id),
                });
            }
        }
        Ok(RevertOutcome::Restored)
    }

    /// One-click "Undo Everything" (A6.7): newest first; reports what failed.
    pub fn undo_everything(&mut self) -> Result<UndoReport, EngineError> {
        let state = self.journal.state();
        let mut report = UndoReport {
            restored: Vec::new(),
            failed: Vec::new(),
        };
        for txn in state.undo_order() {
            match self.revert_active(txn, "undo everything")? {
                RevertOutcome::Restored => report.restored.push(txn.begin.txn_id),
                RevertOutcome::Failed { error } => report.failed.push((txn.begin.txn_id, error)),
            }
        }
        Ok(report)
    }
}
