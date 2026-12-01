use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Hive {
    #[serde(rename = "HKCU")]
    CurrentUser,
    #[serde(rename = "HKLM")]
    LocalMachine,
}

/// A registry value address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegKey {
    pub hive: Hive,
    /// Subkey path with backslashes, no leading backslash.
    pub path: String,
    pub value_name: String,
}

impl RegKey {
    /// Canonical text form used as an actuator target: `HKCU\path::value`.
    pub fn to_target(&self) -> String {
        let h = match self.hive {
            Hive::CurrentUser => "HKCU",
            Hive::LocalMachine => "HKLM",
        };
        format!("{h}\\{}::{}", self.path, self.value_name)
    }

    pub fn parse_target(s: &str) -> Option<Self> {
        let (left, value_name) = s.rsplit_once("::")?;
        let (h, path) = left.split_once('\\')?;
        let hive = match h {
            "HKCU" => Hive::CurrentUser,
            "HKLM" => Hive::LocalMachine,
            _ => return None,
        };
        let ok = |t: &str| !t.is_empty() && t.len() <= 255 && !t.chars().any(char::is_control);
        (ok(path)
            && !path.starts_with('\\')
            && !path.contains("\\\\")
            && value_name.len() <= 255
            && !value_name.chars().any(char::is_control))
        .then(|| Self {
            hive,
            path: path.to_owned(),
            value_name: value_name.to_owned(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum RegValue {
    Dword(u32),
    String(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub bits_per_pixel: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceState {
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub image_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlatformError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("access denied: {0}")]
    AccessDenied(String),
    #[error("the change requires a restart to take effect")]
    RestartRequired,
    #[error("operation failed: {0}")]
    Failed(String),
    #[error("timed out: {0}")]
    Timeout(String),
}

/// Everything P2 actuators and probes may touch. Implemented for Windows
/// (`windows_platform`) and the simulator (`torque_hwsim`).
pub trait Platform: Send {
    fn registry_get(&self, key: &RegKey) -> Result<Option<RegValue>, PlatformError>;
    /// `None` deletes the value (used only to restore an absent prior state).
    fn registry_set(&mut self, key: &RegKey, value: Option<&RegValue>)
        -> Result<(), PlatformError>;
    /// Active power scheme GUID, lowercase hyphenated.
    fn power_active_scheme(&self) -> Result<String, PlatformError>;
    fn power_set_active_scheme(&mut self, guid: &str) -> Result<(), PlatformError>;
    fn display_current(&self, device: &str) -> Result<DisplayMode, PlatformError>;
    fn display_modes(&self, device: &str) -> Result<Vec<DisplayMode>, PlatformError>;
    /// Asks whether `mode` can be set without a restart, changing nothing
    /// (ChangeDisplaySettingsEx with CDS_TEST).
    fn display_test(&self, device: &str, mode: &DisplayMode) -> Result<(), PlatformError>;
    fn display_set(&mut self, device: &str, mode: &DisplayMode) -> Result<(), PlatformError>;
    fn service_state(&self, name: &str) -> Result<ServiceState, PlatformError>;
    fn service_stop(&mut self, name: &str) -> Result<(), PlatformError>;
    fn service_start(&mut self, name: &str) -> Result<(), PlatformError>;
    fn processes(&self) -> Result<Vec<ProcessEntry>, PlatformError>;
    /// Default CPU sets of a process; empty = no assignment.
    fn process_cpu_sets(&self, pid: u32) -> Result<Vec<u32>, PlatformError>;
    fn process_set_cpu_sets(&mut self, pid: u32, cpu_sets: &[u32]) -> Result<(), PlatformError>;
}

/// Shared handle so several actuators and probes use one platform.
#[derive(Clone)]
pub struct SharedPlatform(Arc<Mutex<Box<dyn Platform>>>);

impl std::fmt::Debug for SharedPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedPlatform")
    }
}

impl SharedPlatform {
    pub fn new(p: Box<dyn Platform>) -> Self {
        Self(Arc::new(Mutex::new(p)))
    }

    pub fn lock(&self) -> MutexGuard<'_, Box<dyn Platform>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
