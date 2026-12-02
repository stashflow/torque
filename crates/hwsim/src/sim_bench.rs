//! Simulated bench for A/B Proof. Arm switching goes through the journaled
//! engine with the toy `sim.setting` actuator, exactly as a real bench must
//! switch through real actuators. The workload model is a fixture.

use crate::{SimHandle, SimSettingActuator, SimSystem};
use serde_json::json;
use torque_actuator::{
    ActuationContext, ActuatorRegistry, ApplyOutcome, ChangeRequest, Engine, FixedClock, Target,
};
use torque_journal::{MemStorage, TxnId};
use torque_proof::design::Arm;
use torque_proof::runner::{Bench, RunCapture};
use torque_telemetry::{FrameOrigin, FrameRecord};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BenchModel {
    pub base_frame_ms: f64,
    /// Relative frame-time change when the tweak is applied (−0.05 = 5% faster).
    pub treatment_effect: f64,
    /// Uniform noise half-width, relative.
    pub noise: f64,
    /// Frame time grows by this fraction per °C above 50.
    pub thermal_slowdown_per_c: f64,
    /// °C added per run (heat soak); cool_down subtracts `cooldown_c`.
    pub heat_per_run_c: f64,
    pub cooldown_c: f64,
    /// Every n-th frame spikes ×4 when treated (0 = never).
    pub treated_spike_every: usize,
    pub crash_when_treated: bool,
    pub has_temperature: bool,
}

impl Default for BenchModel {
    fn default() -> Self {
        Self {
            base_frame_ms: 10.0,
            treatment_effect: 0.0,
            noise: 0.04,
            thermal_slowdown_per_c: 0.002,
            heat_per_run_c: 0.5,
            cooldown_c: 3.0,
            treated_spike_every: 0,
            crash_when_treated: false,
            has_temperature: true,
        }
    }
}

pub struct SimBench {
    pub model: BenchModel,
    pub sim: SimHandle,
    engine: Engine<MemStorage>,
    applied: Option<TxnId>,
    temperature_c: f64,
    rng: u64,
}

impl std::fmt::Debug for SimBench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimBench")
            .field("model", &self.model)
            .field("applied", &self.applied)
            .finish()
    }
}

pub const BENCH_KEY: &str = "bench/tweak";

impl SimBench {
    pub fn new(model: BenchModel, seed: u64) -> Self {
        let sim = SimHandle::new(SimSystem::preset_single_ccd_amd());
        let mut reg = ActuatorRegistry::new();
        let _ = reg.register(Box::new(SimSettingActuator::new(sim.clone())));
        let (mut engine, _) = match Engine::start(MemStorage::new(), reg, Box::new(FixedClock(1))) {
            Ok(e) => e,
            Err(e) => panic!("in-memory engine cannot fail to start: {e}"),
        };
        let _ = engine.begin_session();
        Self {
            model,
            sim,
            engine,
            applied: None,
            temperature_c: 50.0,
            rng: seed,
        }
    }

    fn uniform(&mut self) -> f64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn treated(&self) -> bool {
        self.sim.lock().settings.get(BENCH_KEY) == Some(&json!(true))
    }

    pub fn journal_records(&self) -> usize {
        self.engine.journal().records().len()
    }
}

impl Bench for SimBench {
    fn set_arm(&mut self, arm: Arm) -> Result<(), String> {
        match (arm, self.applied) {
            (Arm::B, None) => {
                let caps = self.sim.lock().capability_map();
                let ctx = ActuationContext {
                    capabilities: &caps,
                    hardware_key: "sim-bench".into(),
                    title: None,
                    lab_opt_in: false,
                };
                let req = ChangeRequest {
                    actuator_id: SimSettingActuator::ID.into(),
                    target: Target(BENCH_KEY.into()),
                    intended: SimSettingActuator::present(json!(true)),
                    why_key: "ledger.proof.arm_b".into(),
                };
                match self
                    .engine
                    .apply_change(&req, &ctx)
                    .map_err(|e| e.to_string())?
                {
                    ApplyOutcome::Applied { txn_id } => self.applied = Some(txn_id),
                    other => return Err(format!("arm B not applied: {other:?}")),
                }
            }
            (Arm::A, Some(txn)) => {
                self.engine.revert_txn(txn).map_err(|e| e.to_string())?;
                self.applied = None;
            }
            _ => {}
        }
        Ok(())
    }

    fn temperature_c(&mut self) -> Option<f64> {
        self.model.has_temperature.then_some(self.temperature_c)
    }

    fn cool_down(&mut self) {
        self.temperature_c = (self.temperature_c - self.model.cooldown_c).max(40.0);
    }

    fn run(&mut self, duration_ms: f64) -> Result<RunCapture, String> {
        let treated = self.treated();
        let start = self.temperature_c;
        let mut frames = Vec::new();
        let mut t = 0.0;
        let mut i = 0usize;
        while t < duration_ms && i < 1_000_000 {
            let thermal = 1.0 + self.model.thermal_slowdown_per_c * (self.temperature_c - 50.0);
            let effect = if treated {
                1.0 + self.model.treatment_effect
            } else {
                1.0
            };
            let noise = 1.0 + self.model.noise * (2.0 * self.uniform() - 1.0);
            let mut ft = self.model.base_frame_ms * thermal * effect * noise;
            if treated
                && self.model.treated_spike_every > 0
                && i % self.model.treated_spike_every == 0
            {
                ft *= 4.0;
            }
            frames.push(FrameRecord {
                process_name: "SimBench.exe".into(),
                process_id: 1,
                swap_chain: 1,
                runtime: "DXGI".into(),
                sync_interval: 0,
                present_flags: 0,
                present_mode: None,
                allows_tearing: None,
                origin: FrameOrigin::Application,
                cpu_start_ms: t,
                ms_between_presents: ft,
                ms_between_app_start: Some(ft),
                cpu_busy_ms: Some(ft * 0.5),
                cpu_wait_ms: Some(ft * 0.5),
                gpu_latency_ms: Some(0.5),
                gpu_time_ms: Some(ft * 0.9),
                gpu_busy_ms: Some(ft * 0.9),
                gpu_wait_ms: Some(ft * 0.1),
                ms_until_displayed: Some(ft + 2.0),
                displayed: Some(true),
            });
            t += ft;
            i += 1;
        }
        self.temperature_c += self.model.heat_per_run_c;
        Ok(RunCapture {
            frames,
            start_temperature_c: self.model.has_temperature.then_some(start),
            end_temperature_c: self.model.has_temperature.then_some(self.temperature_c),
            crashed: treated && self.model.crash_when_treated,
        })
    }
}
