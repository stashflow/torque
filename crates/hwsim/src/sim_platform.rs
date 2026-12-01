//! Simulated Windows platform for P2 actuators, with fault injection.

use std::collections::{BTreeMap, BTreeSet};
use torque_system::{
    DisplayMode, Platform, PlatformError, ProcessEntry, RegKey, RegValue, ServiceState,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimPlatformFaults {
    /// Display changes report "restart required".
    pub display_needs_restart: bool,
    /// Services whose stop request times out.
    pub service_stop_timeout: BTreeSet<String>,
    /// Registry paths whose writes are denied.
    pub registry_denied: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimPlatformState {
    pub registry: BTreeMap<RegKey, RegValue>,
    pub power_scheme: String,
    pub display_current: BTreeMap<String, DisplayMode>,
    pub display_modes: BTreeMap<String, Vec<DisplayMode>>,
    pub services: BTreeMap<String, bool>,
    pub processes: Vec<ProcessEntry>,
    pub cpu_sets: BTreeMap<u32, Vec<u32>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimPlatform {
    pub state: SimPlatformState,
    pub faults: SimPlatformFaults,
}

pub const SIM_DISPLAY: &str = r"\\.\DISPLAY1";

impl SimPlatform {
    /// A desktop at 1920x1080@60 on a 144 Hz-capable display, Balanced power
    /// plan, a search indexer and an updater running. Fixture values only.
    pub fn desktop() -> Self {
        let m = |hz| DisplayMode {
            width: 1920,
            height: 1080,
            refresh_hz: hz,
            bits_per_pixel: 32,
        };
        let mut modes = vec![m(60), m(120), m(144)];
        modes.push(DisplayMode {
            width: 1280,
            height: 720,
            refresh_hz: 60,
            bits_per_pixel: 32,
        });
        Self {
            state: SimPlatformState {
                registry: BTreeMap::new(),
                power_scheme: torque_system::catalog::SCHEME_BALANCED.to_owned(),
                display_current: [(SIM_DISPLAY.to_owned(), m(60))].into(),
                display_modes: [(SIM_DISPLAY.to_owned(), modes)].into(),
                services: [
                    ("WSearch".to_owned(), true),
                    ("ExampleUpdater".to_owned(), true),
                    ("WinDefend".to_owned(), true),
                ]
                .into(),
                processes: vec![
                    ProcessEntry {
                        pid: 4,
                        image_name: "System".into(),
                    },
                    ProcessEntry {
                        pid: 4242,
                        image_name: "SimGame.exe".into(),
                    },
                ],
                cpu_sets: BTreeMap::new(),
            },
            faults: SimPlatformFaults::default(),
        }
    }
}

fn nf(what: impl Into<String>) -> PlatformError {
    PlatformError::NotFound(what.into())
}

impl Platform for SimPlatform {
    fn registry_get(&self, key: &RegKey) -> Result<Option<RegValue>, PlatformError> {
        Ok(self.state.registry.get(key).cloned())
    }

    fn registry_set(
        &mut self,
        key: &RegKey,
        value: Option<&RegValue>,
    ) -> Result<(), PlatformError> {
        if self.faults.registry_denied.contains(&key.path) {
            return Err(PlatformError::AccessDenied(key.to_target()));
        }
        match value {
            Some(v) => self.state.registry.insert(key.clone(), v.clone()),
            None => self.state.registry.remove(key),
        };
        Ok(())
    }

    fn power_active_scheme(&self) -> Result<String, PlatformError> {
        Ok(self.state.power_scheme.clone())
    }

    fn power_set_active_scheme(&mut self, guid: &str) -> Result<(), PlatformError> {
        self.state.power_scheme = guid.to_owned();
        Ok(())
    }

    fn display_current(&self, device: &str) -> Result<DisplayMode, PlatformError> {
        self.state
            .display_current
            .get(device)
            .copied()
            .ok_or_else(|| nf(device))
    }

    fn display_modes(&self, device: &str) -> Result<Vec<DisplayMode>, PlatformError> {
        self.state
            .display_modes
            .get(device)
            .cloned()
            .ok_or_else(|| nf(device))
    }

    fn display_test(&self, device: &str, _mode: &DisplayMode) -> Result<(), PlatformError> {
        self.state
            .display_current
            .get(device)
            .ok_or_else(|| nf(device))?;
        if self.faults.display_needs_restart {
            return Err(PlatformError::RestartRequired);
        }
        Ok(())
    }

    fn display_set(&mut self, device: &str, mode: &DisplayMode) -> Result<(), PlatformError> {
        if self.faults.display_needs_restart {
            return Err(PlatformError::RestartRequired);
        }
        let cur = self
            .state
            .display_current
            .get_mut(device)
            .ok_or_else(|| nf(device))?;
        *cur = *mode;
        Ok(())
    }

    fn service_state(&self, name: &str) -> Result<ServiceState, PlatformError> {
        self.state
            .services
            .get(name)
            .map(|r| ServiceState { running: *r })
            .ok_or_else(|| nf(name))
    }

    fn service_stop(&mut self, name: &str) -> Result<(), PlatformError> {
        if self.faults.service_stop_timeout.contains(name) {
            return Err(PlatformError::Timeout(name.into()));
        }
        *self.state.services.get_mut(name).ok_or_else(|| nf(name))? = false;
        Ok(())
    }

    fn service_start(&mut self, name: &str) -> Result<(), PlatformError> {
        *self.state.services.get_mut(name).ok_or_else(|| nf(name))? = true;
        Ok(())
    }

    fn processes(&self) -> Result<Vec<ProcessEntry>, PlatformError> {
        Ok(self.state.processes.clone())
    }

    fn process_cpu_sets(&self, pid: u32) -> Result<Vec<u32>, PlatformError> {
        if !self.state.processes.iter().any(|p| p.pid == pid) {
            return Err(nf(format!("pid {pid}")));
        }
        Ok(self.state.cpu_sets.get(&pid).cloned().unwrap_or_default())
    }

    fn process_set_cpu_sets(&mut self, pid: u32, cpu_sets: &[u32]) -> Result<(), PlatformError> {
        if !self.state.processes.iter().any(|p| p.pid == pid) {
            return Err(nf(format!("pid {pid}")));
        }
        if cpu_sets.is_empty() {
            self.state.cpu_sets.remove(&pid);
        } else {
            self.state.cpu_sets.insert(pid, cpu_sets.to_vec());
        }
        Ok(())
    }
}

/// Cloneable handle so tests can observe the platform the actuators change.
#[derive(Debug, Clone)]
pub struct SimPlatformHandle(pub std::sync::Arc<std::sync::Mutex<SimPlatform>>);

impl SimPlatformHandle {
    pub fn new(p: SimPlatform) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(p)))
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, SimPlatform> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Platform for SimPlatformHandle {
    fn registry_get(&self, k: &RegKey) -> Result<Option<RegValue>, PlatformError> {
        self.lock().registry_get(k)
    }
    fn registry_set(&mut self, k: &RegKey, v: Option<&RegValue>) -> Result<(), PlatformError> {
        self.lock().registry_set(k, v)
    }
    fn power_active_scheme(&self) -> Result<String, PlatformError> {
        self.lock().power_active_scheme()
    }
    fn power_set_active_scheme(&mut self, g: &str) -> Result<(), PlatformError> {
        self.lock().power_set_active_scheme(g)
    }
    fn display_current(&self, d: &str) -> Result<DisplayMode, PlatformError> {
        self.lock().display_current(d)
    }
    fn display_modes(&self, d: &str) -> Result<Vec<DisplayMode>, PlatformError> {
        self.lock().display_modes(d)
    }
    fn display_test(&self, d: &str, m: &DisplayMode) -> Result<(), PlatformError> {
        self.lock().display_test(d, m)
    }
    fn display_set(&mut self, d: &str, m: &DisplayMode) -> Result<(), PlatformError> {
        self.lock().display_set(d, m)
    }
    fn service_state(&self, n: &str) -> Result<ServiceState, PlatformError> {
        self.lock().service_state(n)
    }
    fn service_stop(&mut self, n: &str) -> Result<(), PlatformError> {
        self.lock().service_stop(n)
    }
    fn service_start(&mut self, n: &str) -> Result<(), PlatformError> {
        self.lock().service_start(n)
    }
    fn processes(&self) -> Result<Vec<ProcessEntry>, PlatformError> {
        self.lock().processes()
    }
    fn process_cpu_sets(&self, pid: u32) -> Result<Vec<u32>, PlatformError> {
        self.lock().process_cpu_sets(pid)
    }
    fn process_set_cpu_sets(&mut self, pid: u32, s: &[u32]) -> Result<(), PlatformError> {
        self.lock().process_set_cpu_sets(pid, s)
    }
}
