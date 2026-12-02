//! Simulated machine. Every number here is a fixture chosen for tests, not a
//! claim about real hardware, and every fact it produces is tagged
//! [`FactSource::Simulated`] so it can never reach a receipt or marketing.

pub mod sim_bench;
pub mod sim_platform;
pub mod sim_queue;
pub mod synth;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use torque_actuator::{
    ActuationContext, Actuator, ActuatorError, RiskClass, StateSnapshot, Target, Tier,
};
use torque_capability::{
    CapabilityMap, CpuInfo, CpuVendor, Fact, FactSource, GpuInfo, GpuVendor, GraphicsApi,
};
use torque_policy::{ActionClass, ActionDescriptor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreKind {
    Performance,
    Efficiency,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimCore {
    pub kind: CoreKind,
    pub ccd: u32,
    pub stacked_cache: bool,
    pub threads: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimCpu {
    pub vendor: CpuVendor,
    pub name: String,
    pub cores: Vec<SimCore>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimGpu {
    pub vendor: GpuVendor,
    pub name: String,
    pub integrated: bool,
    pub vram_bytes: u64,
    pub driver_version: String,
    pub resizable_bar: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimMemory {
    pub channels_populated: u32,
    pub configured_mts: u32,
    pub rated_mts: u32,
    pub capacity_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimProcess {
    pub pid: u32,
    pub image_name: String,
    pub is_game: bool,
    /// Simulated anti-cheat marker, for classifier tests.
    pub anti_cheat_marker: Option<String>,
}

/// Faults to inject into the toy setting actuator, keyed by setting key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimFaults {
    pub fail_snapshot: BTreeSet<String>,
    pub fail_apply: BTreeSet<String>,
    /// Apply "succeeds" but writes a different value, so verify fails.
    pub silently_wrong_apply: BTreeSet<String>,
    /// Apply writes the value and then reports an error (partial application).
    pub apply_then_error: BTreeSet<String>,
    pub fail_revert: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimSystem {
    pub cpu: SimCpu,
    pub gpus: Vec<SimGpu>,
    pub memory: SimMemory,
    pub os_build: String,
    pub vrr_display: bool,
    pub on_battery: bool,
    /// Registry-like key/value store mutated by simulated actuators.
    pub settings: BTreeMap<String, Value>,
    pub processes: Vec<SimProcess>,
    pub faults: SimFaults,
}

fn sim<T>(value: T) -> Fact<T> {
    Fact::known(value, FactSource::Simulated)
}

fn cores(kind: CoreKind, count: u32, ccd: u32, stacked: bool, threads: u32) -> Vec<SimCore> {
    (0..count)
        .map(|_| SimCore {
            kind,
            ccd,
            stacked_cache: stacked,
            threads,
        })
        .collect()
}

impl SimSystem {
    /// Single-CCD AMD CPU with one discrete AMD GPU (the owner's lab class,
    /// per C5; the specific figures are fixtures).
    pub fn preset_single_ccd_amd() -> Self {
        Self {
            cpu: SimCpu {
                vendor: CpuVendor::Amd,
                name: "SIMULATED 8-core single-CCD CPU".into(),
                cores: cores(CoreKind::Performance, 8, 0, false, 2),
            },
            gpus: vec![SimGpu {
                vendor: GpuVendor::Amd,
                name: "SIMULATED discrete GPU".into(),
                integrated: false,
                vram_bytes: 16 << 30,
                driver_version: "sim-1.0".into(),
                resizable_bar: true,
            }],
            memory: SimMemory {
                channels_populated: 2,
                configured_mts: 6000,
                rated_mts: 6000,
                capacity_bytes: 32 << 30,
            },
            os_build: "sim-os-1".into(),
            vrr_display: true,
            on_battery: false,
            settings: BTreeMap::new(),
            processes: Vec::new(),
            faults: SimFaults::default(),
        }
    }

    /// Hybrid (P/E core) CPU with an integrated plus discrete GPU (laptop-like).
    pub fn preset_hybrid_laptop() -> Self {
        let mut s = Self::preset_single_ccd_amd();
        s.cpu = SimCpu {
            vendor: CpuVendor::Intel,
            name: "SIMULATED hybrid CPU".into(),
            cores: [
                cores(CoreKind::Performance, 6, 0, false, 2),
                cores(CoreKind::Efficiency, 8, 0, false, 1),
            ]
            .concat(),
        };
        s.gpus = vec![
            SimGpu {
                vendor: GpuVendor::Intel,
                name: "SIMULATED integrated GPU".into(),
                integrated: true,
                vram_bytes: 0,
                driver_version: "sim-1.0".into(),
                resizable_bar: false,
            },
            SimGpu {
                vendor: GpuVendor::Nvidia,
                name: "SIMULATED discrete GPU".into(),
                integrated: false,
                vram_bytes: 8 << 30,
                driver_version: "sim-1.0".into(),
                resizable_bar: false,
            },
        ];
        s.on_battery = true;
        s
    }

    /// Two CCDs, one with stacked cache.
    pub fn preset_dual_ccd_stacked_cache() -> Self {
        let mut s = Self::preset_single_ccd_amd();
        s.cpu = SimCpu {
            vendor: CpuVendor::Amd,
            name: "SIMULATED dual-CCD CPU".into(),
            cores: [
                cores(CoreKind::Performance, 8, 0, true, 2),
                cores(CoreKind::Performance, 8, 1, false, 2),
            ]
            .concat(),
        };
        s
    }

    pub fn capability_map(&self) -> CapabilityMap {
        let ccds: BTreeSet<u32> = self.cpu.cores.iter().map(|c| c.ccd).collect();
        let kinds: BTreeSet<_> = self
            .cpu
            .cores
            .iter()
            .map(|c| matches!(c.kind, CoreKind::Efficiency))
            .collect();
        CapabilityMap {
            gpus: self
                .gpus
                .iter()
                .map(|g| GpuInfo {
                    vendor: g.vendor,
                    name: g.name.clone(),
                    integrated: sim(g.integrated),
                    dedicated_vram_bytes: sim(g.vram_bytes),
                    driver_version: sim(g.driver_version.clone()),
                    resizable_bar_enabled: sim(g.resizable_bar),
                })
                .collect(),
            cpu: CpuInfo {
                vendor: self.cpu.vendor,
                name: self.cpu.name.clone(),
                logical_processors: sim(self.cpu.cores.iter().map(|c| c.threads).sum()),
                hybrid: sim(kinds.len() > 1),
                ccd_count: sim(u32::try_from(ccds.len()).unwrap_or(u32::MAX)),
                has_stacked_cache: sim(self.cpu.cores.iter().any(|c| c.stacked_cache)),
            },
            os_build: sim(self.os_build.clone()),
            apis: [
                (GraphicsApi::D3d11, sim(true)),
                (GraphicsApi::D3d12, sim(true)),
                (GraphicsApi::Vulkan, sim(true)),
            ]
            .into_iter()
            .collect(),
            vrr_capable_display: sim(self.vrr_display),
            npu_present: sim(false),
            etw_present_events: sim(true),
            on_battery: sim(self.on_battery),
            platform_apis: torque_capability::KNOWN_PLATFORM_APIS
                .iter()
                .map(|n| ((*n).to_owned(), sim(true)))
                .collect(),
        }
    }

    pub fn hardware_key(&self) -> String {
        format!(
            "sim:{}:{}",
            self.cpu.name,
            self.gpus
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
                .join("+")
        )
    }
}

/// Shared handle, so several actuators and the test can observe one machine.
#[derive(Debug, Clone)]
pub struct SimHandle(Arc<Mutex<SimSystem>>);

impl SimHandle {
    pub fn new(system: SimSystem) -> Self {
        Self(Arc::new(Mutex::new(system)))
    }

    /// Poisoning only follows a panic in another test thread; recover the data.
    pub fn lock(&self) -> MutexGuard<'_, SimSystem> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn snapshot_system(&self) -> SimSystem {
        self.lock().clone()
    }
}

/// Simulated keys under these prefixes stand for real protected areas, so the
/// toy actuator describes them with the matching forbidden policy class and
/// the policy engine (not the actuator) refuses them.
pub const SIM_PROTECTED_PREFIXES: &[&str] = &["security/", "boot/", "update/"];

/// Toy R1 actuator over the simulated settings store. State encoding:
/// `{"present": false}` or `{"present": true, "value": <scalar>}`, so "absent"
/// is never conflated with a zero or empty value.
#[derive(Debug, Clone)]
pub struct SimSettingActuator {
    sim: SimHandle,
}

impl SimSettingActuator {
    pub const ID: &'static str = "sim.setting";

    pub fn new(sim: SimHandle) -> Self {
        Self { sim }
    }

    pub fn present(value: Value) -> StateSnapshot {
        StateSnapshot(json!({"present": true, "value": value}))
    }

    pub fn absent() -> StateSnapshot {
        StateSnapshot(json!({"present": false}))
    }

    fn decode(state: &StateSnapshot) -> Result<Option<Value>, ActuatorError> {
        let obj = state
            .0
            .as_object()
            .ok_or_else(|| ActuatorError::BadState("not an object".into()))?;
        match obj.get("present").and_then(Value::as_bool) {
            Some(false) if obj.len() == 1 => Ok(None),
            Some(true) if obj.len() == 2 => match obj.get("value") {
                Some(v) if !v.is_object() && !v.is_array() && !v.is_null() => Ok(Some(v.clone())),
                _ => Err(ActuatorError::BadState(
                    "value must be a non-null scalar".into(),
                )),
            },
            _ => Err(ActuatorError::BadState("malformed setting state".into())),
        }
    }

    fn write(&self, key: &str, value: Option<Value>) {
        let mut sys = self.sim.lock();
        match value {
            Some(v) => {
                sys.settings.insert(key.to_owned(), v);
            }
            None => {
                sys.settings.remove(key);
            }
        }
    }
}

fn valid_key(target: &Target) -> Result<&str, ActuatorError> {
    let k = target.0.as_str();
    if k.is_empty() || k.len() > 256 || k.chars().any(char::is_control) {
        return Err(ActuatorError::BadTarget(target.0.clone()));
    }
    Ok(k)
}

impl Actuator for SimSettingActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }

    fn tier(&self) -> Tier {
        Tier::Safe
    }

    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }

    fn required_capabilities(&self) -> Vec<torque_capability::Capability> {
        Vec::new()
    }

    fn describe(
        &self,
        target: &Target,
        _intended: &StateSnapshot,
    ) -> Result<ActionDescriptor, ActuatorError> {
        let key = valid_key(target)?;
        let class = if key.starts_with("security/") {
            ActionClass::SecurityProtectionChange {
                what: key.to_owned(),
            }
        } else if key.starts_with("boot/") {
            ActionClass::BootConfigurationChange
        } else if key.starts_with("update/") {
            ActionClass::WindowsUpdateChange
        } else {
            ActionClass::Simulated {
                key: key.to_owned(),
            }
        };
        Ok(ActionDescriptor {
            class,
            reversible: true,
        })
    }

    fn preconditions(
        &self,
        target: &Target,
        intended: &StateSnapshot,
        _ctx: &ActuationContext<'_>,
    ) -> Result<(), String> {
        valid_key(target).map_err(|e| e.to_string())?;
        Self::decode(intended)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn snapshot(&self, target: &Target) -> Result<StateSnapshot, ActuatorError> {
        let key = valid_key(target)?;
        let sys = self.sim.lock();
        if sys.faults.fail_snapshot.contains(key) {
            return Err(ActuatorError::Platform("injected snapshot failure".into()));
        }
        Ok(match sys.settings.get(key) {
            Some(v) => Self::present(v.clone()),
            None => Self::absent(),
        })
    }

    fn apply(&mut self, target: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let key = valid_key(target)?;
        let value = Self::decode(intended)?;
        let faults = self.sim.lock().faults.clone();
        if faults.fail_apply.contains(key) {
            return Err(ActuatorError::Platform("injected apply failure".into()));
        }
        if faults.silently_wrong_apply.contains(key) {
            self.write(key, Some(json!("SIMULATED-WRONG-VALUE")));
            return Ok(());
        }
        self.write(key, value);
        if faults.apply_then_error.contains(key) {
            return Err(ActuatorError::Platform("injected partial apply".into()));
        }
        Ok(())
    }

    fn revert(&mut self, target: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        let key = valid_key(target)?;
        let value = Self::decode(prior)?;
        if self.sim.lock().faults.fail_revert.contains(key) {
            return Err(ActuatorError::Platform("injected revert failure".into()));
        }
        self.write(key, value);
        Ok(())
    }
}

/// Probe over the simulated settings store, publishing display facts. Keys
/// that are absent or not numeric are published as `Unknown`, never as 0.
#[derive(Debug, Clone)]
pub struct SimDisplayProbe {
    sim: SimHandle,
}

impl SimDisplayProbe {
    pub fn new(sim: SimHandle) -> Self {
        Self { sim }
    }
}

impl torque_feature::Probe for SimDisplayProbe {
    fn id(&self) -> &'static str {
        "sim.display"
    }

    fn required_capabilities(&self) -> Vec<torque_capability::Capability> {
        Vec::new()
    }

    fn safe_while_gaming(&self) -> bool {
        true
    }

    fn provides(&self) -> Vec<String> {
        vec!["display.refresh_hz".into(), "display.max_refresh_hz".into()]
    }

    fn collect(
        &mut self,
    ) -> Result<Vec<(String, torque_rules::FactValue)>, torque_feature::ProbeError> {
        let sys = self.sim.lock();
        let read = |k: &str| match sys.settings.get(k).and_then(Value::as_f64) {
            Some(v) if v.is_finite() => torque_rules::FactValue::Number(v),
            _ => torque_rules::FactValue::Unknown,
        };
        Ok(vec![
            ("display.refresh_hz".into(), read("display/refresh_hz")),
            (
                "display.max_refresh_hz".into(),
                read("display/max_refresh_hz"),
            ),
        ])
    }
}
