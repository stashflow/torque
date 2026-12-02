//! P2 actuators. Each states its state encoding; "absent" and "unknown" are
//! never encoded as 0. Revert writes back exactly the journaled prior state.

use crate::catalog::{TweakCatalog, SCHEME_BALANCED, SCHEME_HIGH_PERFORMANCE, SCHEME_POWER_SAVER};
use crate::platform::{DisplayMode, PlatformError, RegKey, RegValue, SharedPlatform};
use crate::quiet::{QuietDecision, QuietLists};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use torque_actuator::{
    ActuationContext, Actuator, ActuatorError, RiskClass, StateSnapshot, Target, Tier,
    TitleProtection,
};
use torque_capability::Capability;
use torque_policy::{ActionClass, ActionDescriptor};

fn plat(e: PlatformError) -> ActuatorError {
    ActuatorError::Platform(e.to_string())
}

fn bad_state(msg: &str) -> ActuatorError {
    ActuatorError::BadState(msg.to_owned())
}

fn descriptor(class: ActionClass) -> ActionDescriptor {
    ActionDescriptor {
        class,
        reversible: true,
    }
}

// ------------------------------------------------------------ registry.value

/// Writes one catalog registry value. State: `{"present":false}` or
/// `{"present":true,"value":RegValue}`.
#[derive(Debug, Clone)]
pub struct RegistryValueActuator {
    pub platform: SharedPlatform,
    pub catalog: Arc<TweakCatalog>,
}

impl RegistryValueActuator {
    pub const ID: &'static str = "registry.value";

    pub fn encode(v: Option<&RegValue>) -> StateSnapshot {
        StateSnapshot(match v {
            Some(v) => json!({"present": true, "value": v}),
            None => json!({"present": false}),
        })
    }

    pub fn decode(s: &StateSnapshot) -> Result<Option<RegValue>, ActuatorError> {
        match s.0.get("present").and_then(Value::as_bool) {
            Some(false) => Ok(None),
            Some(true) => serde_json::from_value(s.0.get("value").cloned().unwrap_or(Value::Null))
                .map(Some)
                .map_err(|e| bad_state(&e.to_string())),
            None => Err(bad_state("missing present flag")),
        }
    }

    fn key(t: &Target) -> Result<RegKey, ActuatorError> {
        RegKey::parse_target(&t.0).ok_or_else(|| ActuatorError::BadTarget(t.0.clone()))
    }
}

impl Actuator for RegistryValueActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R2
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        let k = Self::key(t)?;
        Ok(descriptor(ActionClass::RegistryValue {
            path: k.to_target(),
        }))
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let key = Self::key(t).map_err(|e| e.to_string())?;
        let Some(value) = Self::decode(intended).map_err(|e| e.to_string())? else {
            return Err("deleting registry values is only done by revert".into());
        };
        match self.catalog.find(&key, &value) {
            Some(tw) if tw.verified => Ok(()),
            Some(tw) => Err(format!(
                "tweak {} is unverified (no official documentation); refusing",
                tw.id
            )),
            None => Err("registry write is not in the tweak catalog".into()),
        }
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        let k = Self::key(t)?;
        Ok(Self::encode(
            self.platform
                .lock()
                .registry_get(&k)
                .map_err(plat)?
                .as_ref(),
        ))
    }
    fn apply(&mut self, t: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let k = Self::key(t)?;
        let v = Self::decode(intended)?;
        self.platform
            .lock()
            .registry_set(&k, v.as_ref())
            .map_err(plat)
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        self.apply(t, prior)
    }
}

// ------------------------------------------------------------ power.plan

/// Active power scheme. Target `active`; state `{"scheme":"<guid>"}`. Only
/// the three default schemes may be *applied*; revert restores any prior.
#[derive(Debug, Clone)]
pub struct PowerPlanActuator {
    pub platform: SharedPlatform,
}

impl PowerPlanActuator {
    pub const ID: &'static str = "power.plan";

    pub fn state(guid: &str) -> StateSnapshot {
        StateSnapshot(json!({"scheme": guid.to_ascii_lowercase()}))
    }

    fn guid(s: &StateSnapshot) -> Result<String, ActuatorError> {
        let g =
            s.0.get("scheme")
                .and_then(Value::as_str)
                .ok_or_else(|| bad_state("missing scheme"))?;
        let ok = g.len() == 36 && g.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if ok {
            Ok(g.to_ascii_lowercase())
        } else {
            Err(bad_state("scheme is not a GUID"))
        }
    }
}

impl Actuator for PowerPlanActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R2
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        if t.0 != "active" {
            return Err(ActuatorError::BadTarget(t.0.clone()));
        }
        Ok(descriptor(ActionClass::PowerPlan))
    }
    fn preconditions(
        &self,
        _: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let g = Self::guid(intended).map_err(|e| e.to_string())?;
        if [SCHEME_POWER_SAVER, SCHEME_BALANCED, SCHEME_HIGH_PERFORMANCE].contains(&g.as_str()) {
            Ok(())
        } else {
            Err("only the default power schemes may be applied".into())
        }
    }
    fn snapshot(&self, _: &Target) -> Result<StateSnapshot, ActuatorError> {
        Ok(Self::state(
            &self.platform.lock().power_active_scheme().map_err(plat)?,
        ))
    }
    fn apply(&mut self, _: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let g = Self::guid(intended)?;
        self.platform
            .lock()
            .power_set_active_scheme(&g)
            .map_err(plat)
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        self.apply(t, prior)
    }
}

// ------------------------------------------------------------ display.refresh

/// Display mode of one device; Clean Lane only changes the refresh rate.
/// Target = device name; state `{"mode": DisplayMode}`.
#[derive(Debug, Clone)]
pub struct DisplayRefreshActuator {
    pub platform: SharedPlatform,
}

impl DisplayRefreshActuator {
    pub const ID: &'static str = "display.refresh";

    pub fn state(m: &DisplayMode) -> StateSnapshot {
        StateSnapshot(json!({"mode": m}))
    }

    fn mode(s: &StateSnapshot) -> Result<DisplayMode, ActuatorError> {
        serde_json::from_value(s.0.get("mode").cloned().unwrap_or(Value::Null))
            .map_err(|e| bad_state(&e.to_string()))
    }

    fn device(t: &Target) -> Result<&str, ActuatorError> {
        let d = t.0.as_str();
        if d.is_empty() || d.len() > 64 || d.chars().any(char::is_control) {
            return Err(ActuatorError::BadTarget(t.0.clone()));
        }
        Ok(d)
    }
}

impl Actuator for DisplayRefreshActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        Self::device(t)?;
        Ok(descriptor(ActionClass::DisplayMode))
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let dev = Self::device(t).map_err(|e| e.to_string())?;
        let want = Self::mode(intended).map_err(|e| e.to_string())?;
        let p = self.platform.lock();
        let cur = p.display_current(dev).map_err(|e| e.to_string())?;
        if (want.width, want.height, want.bits_per_pixel)
            != (cur.width, cur.height, cur.bits_per_pixel)
        {
            return Err("only the refresh rate may change; resolution and depth must stay".into());
        }
        if !p
            .display_modes(dev)
            .map_err(|e| e.to_string())?
            .contains(&want)
        {
            return Err("mode is not reported as supported by the display".into());
        }
        // A mode that would need a restart is refused before anything is
        // journaled: its revert would need a restart too.
        p.display_test(dev, &want)
            .map_err(|e| format!("display test failed: {e}"))
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        Ok(Self::state(
            &self
                .platform
                .lock()
                .display_current(Self::device(t)?)
                .map_err(plat)?,
        ))
    }
    fn apply(&mut self, t: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let m = Self::mode(intended)?;
        self.platform
            .lock()
            .display_set(Self::device(t)?, &m)
            .map_err(plat)
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        self.apply(t, prior)
    }
}

// ------------------------------------------------------------ service.quiesce

/// Quiet Mode: stop a user-allowlisted service for the session, start it
/// again on revert. Start type is never changed. State `{"running":bool}`.
#[derive(Debug, Clone)]
pub struct ServiceQuiesceActuator {
    pub platform: SharedPlatform,
    pub lists: Arc<Mutex<QuietLists>>,
}

impl ServiceQuiesceActuator {
    pub const ID: &'static str = "service.quiesce";

    pub fn state(running: bool) -> StateSnapshot {
        StateSnapshot(json!({"running": running}))
    }

    fn running(s: &StateSnapshot) -> Result<bool, ActuatorError> {
        s.0.get("running")
            .and_then(Value::as_bool)
            .ok_or_else(|| bad_state("missing running"))
    }

    fn name(t: &Target) -> Result<&str, ActuatorError> {
        let n = t.0.as_str();
        if n.is_empty()
            || n.len() > 256
            || n.contains(['\\', '/'])
            || n.chars().any(char::is_control)
        {
            return Err(ActuatorError::BadTarget(t.0.clone()));
        }
        Ok(n)
    }
}

impl Actuator for ServiceQuiesceActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        Ok(descriptor(ActionClass::BackgroundProcessControl {
            image_name: Self::name(t)?.to_owned(),
        }))
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let n = Self::name(t).map_err(|e| e.to_string())?;
        if Self::running(intended).map_err(|e| e.to_string())? {
            return Err("Quiet Mode only stops services; starting happens by revert".into());
        }
        match self
            .lists
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .decide(n)
        {
            QuietDecision::Allowed => Ok(()),
            QuietDecision::Denylisted => Err(format!("{n} is on the hard denylist")),
            QuietDecision::NotAllowlisted => {
                Err(format!("{n} is not on the user's Quiet Mode allowlist"))
            }
        }
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        Ok(Self::state(
            self.platform
                .lock()
                .service_state(Self::name(t)?)
                .map_err(plat)?
                .running,
        ))
    }
    fn apply(&mut self, t: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let n = Self::name(t)?;
        let mut p = self.platform.lock();
        if Self::running(intended)? {
            p.service_start(n).map_err(plat)
        } else {
            p.service_stop(n).map_err(plat)
        }
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        self.apply(t, prior)
    }
}

// ------------------------------------------------------------ process.cpu_sets

/// Hybrid Steer: default CPU sets of a process Torque itself launched, for a
/// title positively classified not protected. Target `pid:<pid>:<image>`;
/// state `{"cpu_sets":[ids]}` (empty = no assignment).
#[derive(Debug, Clone)]
pub struct CpuSetsActuator {
    pub platform: SharedPlatform,
    /// PIDs of processes Torque launched in this session.
    pub launched: Arc<Mutex<BTreeSet<u32>>>,
}

impl CpuSetsActuator {
    pub const ID: &'static str = "process.cpu_sets";

    pub fn target(pid: u32, image: &str) -> Target {
        Target(format!("pid:{pid}:{image}"))
    }

    pub fn state(sets: &[u32]) -> StateSnapshot {
        StateSnapshot(json!({"cpu_sets": sets}))
    }

    fn parse(t: &Target) -> Result<(u32, &str), ActuatorError> {
        let rest =
            t.0.strip_prefix("pid:")
                .ok_or_else(|| ActuatorError::BadTarget(t.0.clone()))?;
        let (pid, image) = rest
            .split_once(':')
            .ok_or_else(|| ActuatorError::BadTarget(t.0.clone()))?;
        let pid = pid
            .parse()
            .map_err(|_| ActuatorError::BadTarget(t.0.clone()))?;
        if image.is_empty() || image.contains(['\\', '/']) {
            return Err(ActuatorError::BadTarget(t.0.clone()));
        }
        Ok((pid, image))
    }

    fn sets(s: &StateSnapshot) -> Result<Vec<u32>, ActuatorError> {
        serde_json::from_value(s.0.get("cpu_sets").cloned().unwrap_or(Value::Null))
            .map_err(|e| bad_state(&e.to_string()))
    }
}

impl Actuator for CpuSetsActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        let (_, image) = Self::parse(t)?;
        Ok(descriptor(ActionClass::ProcessScheduling {
            image_name: image.to_owned(),
            raise_above_normal: false,
        }))
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        ctx: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let (pid, image) = Self::parse(t).map_err(|e| e.to_string())?;
        Self::sets(intended).map_err(|e| e.to_string())?;
        // A game title must be positively classified not protected; a
        // product-launched process with no title (e.g. a bench scene) is fine.
        if let Some(t) = ctx.title.as_ref() {
            if !matches!(t.protection, TitleProtection::NotProtected { .. }) {
                return Err(
                    "Hybrid Steer never touches a title that is protected or unclassified".into(),
                );
            }
        }
        if !self
            .launched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&pid)
        {
            return Err("Hybrid Steer only touches processes Torque launched".into());
        }
        let procs = self
            .platform
            .lock()
            .processes()
            .map_err(|e| e.to_string())?;
        if !procs
            .iter()
            .any(|p| p.pid == pid && p.image_name.eq_ignore_ascii_case(image))
        {
            return Err("pid no longer belongs to that image".into());
        }
        Ok(())
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        let (pid, _) = Self::parse(t)?;
        Ok(Self::state(
            &self.platform.lock().process_cpu_sets(pid).map_err(plat)?,
        ))
    }
    fn apply(&mut self, t: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let (pid, _) = Self::parse(t)?;
        self.platform
            .lock()
            .process_set_cpu_sets(pid, &Self::sets(intended)?)
            .map_err(plat)
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        self.apply(t, prior)
    }
}

// ------------------------------------------------------------ startup.run_entry

/// Startup Steward: reversibly disable one startup program by removing its
/// value from a documented Run key (Microsoft Learn, "Run and RunOnce
/// Registry Keys": HKCU/HKLM `Software\Microsoft\Windows\CurrentVersion\Run`).
/// RunOnce entries are transient by design and never touched. Revert writes
/// the exact prior data back. State as `RegistryValueActuator`.
#[derive(Debug, Clone)]
pub struct StartupEntryActuator {
    pub platform: SharedPlatform,
}

pub const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

impl StartupEntryActuator {
    pub const ID: &'static str = "startup.run_entry";

    pub fn target(hive: crate::platform::Hive, name: &str) -> Target {
        Target(
            RegKey {
                hive,
                path: RUN_KEY_PATH.into(),
                value_name: name.into(),
            }
            .to_target(),
        )
    }

    fn key(t: &Target) -> Result<RegKey, ActuatorError> {
        let k = RegKey::parse_target(&t.0).ok_or_else(|| ActuatorError::BadTarget(t.0.clone()))?;
        if !k.path.eq_ignore_ascii_case(RUN_KEY_PATH) || k.value_name.trim().is_empty() {
            return Err(ActuatorError::BadTarget(format!(
                "{} is not a value under a documented Run key",
                t.0
            )));
        }
        Ok(k)
    }
}

impl Actuator for StartupEntryActuator {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn tier(&self) -> Tier {
        Tier::Safe
    }
    fn risk(&self) -> RiskClass {
        RiskClass::R1
    }
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        let k = Self::key(t)?;
        // Screen both the key path and the entry name (e.g. a security
        // product's tray entry) through the policy engine.
        Ok(descriptor(ActionClass::RegistryValue {
            path: format!("{}::{}", k.to_target(), k.value_name),
        }))
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let k = Self::key(t).map_err(|e| e.to_string())?;
        if RegistryValueActuator::decode(intended)
            .map_err(|e| e.to_string())?
            .is_some()
        {
            return Err("Startup Steward only disables entries; re-enabling is revert".into());
        }
        if self
            .platform
            .lock()
            .registry_get(&k)
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Err("no such startup entry".into());
        }
        Ok(())
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        let k = Self::key(t)?;
        Ok(RegistryValueActuator::encode(
            self.platform
                .lock()
                .registry_get(&k)
                .map_err(plat)?
                .as_ref(),
        ))
    }
    fn apply(&mut self, t: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        let k = Self::key(t)?;
        let v = RegistryValueActuator::decode(intended)?;
        self.platform
            .lock()
            .registry_set(&k, v.as_ref())
            .map_err(plat)
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        self.apply(t, prior)
    }
}
