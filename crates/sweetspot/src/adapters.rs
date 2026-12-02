//! Settings adapters and the journaled settings-file actuator.
//!
//! * `UeIniAdapter` — UE-style INI, with the file path and every key taken
//!   from a profile pack (`game.<title>.settings_path`, `game.<title>.settings`).
//!   Shipped packs leave them `unset` until the owner supplies a verified
//!   file from a real install, so the adapter detects nothing.
//! * `BenchRigAdapter` — the Torque Bench Rig's JSON scene settings.
//! * `SettingsFileActuator` — writes a whole file only if the adapter proves
//!   the change touches nothing but allowed keys; journal holds the prior bytes.

use crate::ini::IniDocument;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use torque_actuator::{
    ActuationContext, Actuator, ActuatorError, RiskClass, StateSnapshot, Target, Tier,
};
use torque_feature::{
    SettingsAdapter, SettingsChange, SettingsDocument, SettingsError, SettingsKey, SettingsLocation,
};
use torque_policy::{ActionClass, ActionDescriptor};
use torque_profiles::{BuildContext, Lookup, ProfilePack};

/// Which kind of work a setting mostly costs (for bottleneck-aware pruning).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostDomain {
    Gpu,
    Cpu,
    Vram,
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingDef {
    pub name: String,
    pub section: String,
    pub key: String,
    pub allowed: Vec<String>,
    pub cost_domain: CostDomain,
}

const MAX_SETTINGS_BYTES: usize = 1 << 20;

fn io(e: std::io::Error) -> SettingsError {
    SettingsError::Io(e.to_string())
}

fn read_capped(p: &Path) -> Result<Vec<u8>, SettingsError> {
    let meta = std::fs::symlink_metadata(p).map_err(|_| SettingsError::NotFound)?;
    if !meta.is_file() {
        return Err(SettingsError::Io(
            "not a regular file (links are refused)".into(),
        ));
    }
    if meta.len() > MAX_SETTINGS_BYTES as u64 {
        return Err(SettingsError::Io("file too large".into()));
    }
    std::fs::read(p).map_err(io)
}

/// Writes via a sibling temp file and rename, so a crash never leaves a
/// half-written settings file. Writes and flushes through one writable
/// handle: on Windows `sync_all` (FlushFileBuffers) fails with
/// ERROR_ACCESS_DENIED on a read-only handle.
fn write_atomic(p: &Path, bytes: &[u8]) -> Result<(), SettingsError> {
    use std::io::Write;
    let tmp = p.with_extension("torque-tmp");
    std::fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        })
        .map_err(io)?;
    std::fs::rename(&tmp, p).map_err(io)
}

#[derive(Debug, Clone)]
pub struct UeIniAdapter {
    title: String,
    path: Option<PathBuf>,
    settings: Vec<SettingDef>,
    /// Why detection is impossible, if it is.
    pub unset_reason: Option<String>,
}

impl UeIniAdapter {
    /// `vars` resolves `{name}` placeholders in the path template (e.g.
    /// `localappdata`), supplied by the platform layer.
    pub fn from_pack(title: &str, pack: &ProfilePack, vars: &BTreeMap<String, String>) -> Self {
        let ctx = BuildContext {
            title: Some(title.to_owned()),
            ..BuildContext::default()
        };
        let mut reasons = Vec::new();
        let path = match pack.lookup(&format!("game.{title}.settings_path"), &ctx) {
            Lookup::Verified(v, _) => v.as_str().map(|t| {
                let mut s = t.to_owned();
                for (k, v) in vars {
                    s = s.replace(&format!("{{{k}}}"), v);
                }
                PathBuf::from(s)
            }),
            Lookup::Unverified(..) => {
                reasons.push("settings path is unverified".to_owned());
                None
            }
            Lookup::Unset { missing } => {
                reasons.push(format!("settings path unset: {missing}"));
                None
            }
            Lookup::NotApplicable => {
                reasons.push("no settings path entry".to_owned());
                None
            }
        };
        let settings = match pack.lookup(&format!("game.{title}.settings"), &ctx) {
            Lookup::Verified(v, _) => serde_json::from_value(v.clone()).unwrap_or_else(|e| {
                reasons.push(format!("settings list malformed: {e}"));
                Vec::new()
            }),
            Lookup::Unset { missing } => {
                reasons.push(format!("settings keys unset: {missing}"));
                Vec::new()
            }
            _ => {
                reasons.push("settings keys not verified".to_owned());
                Vec::new()
            }
        };
        let unset_reason = (!reasons.is_empty() || path.is_none() || settings.is_empty())
            .then(|| reasons.join("; "));
        Self {
            title: title.to_owned(),
            path,
            settings,
            unset_reason,
        }
    }

    pub fn settings(&self) -> &[SettingDef] {
        &self.settings
    }

    fn def(&self, name: &str) -> Option<&SettingDef> {
        self.settings.iter().find(|d| d.name == name)
    }
}

impl SettingsAdapter for UeIniAdapter {
    fn id(&self) -> &'static str {
        "ue-ini"
    }

    fn detect(&self) -> Result<Option<SettingsLocation>, SettingsError> {
        if self.unset_reason.is_some() {
            return Ok(None);
        }
        Ok(self
            .path
            .as_ref()
            .filter(|p| p.is_file())
            .map(|p| SettingsLocation {
                path: p.display().to_string(),
            }))
    }

    fn read(&self, at: &SettingsLocation) -> Result<SettingsDocument, SettingsError> {
        let bytes = read_capped(Path::new(&at.path))?;
        let doc = IniDocument::parse(&bytes).map_err(|e| SettingsError::Parse(e.to_string()))?;
        let all = doc.values();
        let values = self
            .settings
            .iter()
            .filter_map(|d| {
                all.get(&(d.section.clone(), d.key.clone()))
                    .map(|v| (d.name.clone(), v.clone()))
            })
            .collect();
        Ok(SettingsDocument {
            original_bytes: bytes,
            values,
        })
    }

    fn patch(
        &self,
        doc: &SettingsDocument,
        changes: &[SettingsChange],
    ) -> Result<Vec<u8>, SettingsError> {
        let mut ini = IniDocument::parse(&doc.original_bytes)
            .map_err(|e| SettingsError::Parse(e.to_string()))?;
        for c in changes {
            let d = self
                .def(&c.key)
                .ok_or_else(|| SettingsError::UnknownKey(c.key.clone()))?;
            if !d.allowed.contains(&c.value) {
                return Err(SettingsError::BadValue {
                    key: c.key.clone(),
                    value: c.value.clone(),
                });
            }
            ini.set(&d.section, &d.key, &c.value)
                .map_err(|e| SettingsError::Parse(e.to_string()))?;
        }
        Ok(ini.to_bytes())
    }

    fn schema(&self) -> Vec<SettingsKey> {
        self.settings.iter().map(|d| d.name.clone()).collect()
    }

    fn backup(&self, at: &SettingsLocation) -> Result<Vec<u8>, SettingsError> {
        read_capped(Path::new(&at.path))
    }

    fn restore(&self, at: &SettingsLocation, original: &[u8]) -> Result<(), SettingsError> {
        write_atomic(Path::new(&at.path), original)
    }

    fn validate_transition(&self, current: &[u8], next: &[u8]) -> Result<(), SettingsError> {
        let parse = |b| IniDocument::parse(b).map_err(|e| SettingsError::Parse(e.to_string()));
        let (a, b) = (parse(current)?, parse(next)?);
        // Rebuild the expected file by applying only the schema-key changes.
        let (va, vb) = (a.values(), b.values());
        let mut expected = a.clone();
        for d in &self.settings {
            let k = (d.section.clone(), d.key.clone());
            if va.get(&k) != vb.get(&k) {
                let v = vb
                    .get(&k)
                    .ok_or_else(|| SettingsError::UnknownKey(d.name.clone()))?;
                if !d.allowed.contains(v) {
                    return Err(SettingsError::BadValue {
                        key: d.name.clone(),
                        value: v.clone(),
                    });
                }
                expected
                    .set(&d.section, &d.key, v)
                    .map_err(|e| SettingsError::Parse(e.to_string()))?;
            }
        }
        if expected.to_bytes() == next {
            Ok(())
        } else {
            Err(SettingsError::Parse(format!(
                "{}: change touches bytes outside the allowed keys",
                self.title
            )))
        }
    }
}

/// Torque Bench Rig scene settings: a JSON object of non-negative integer knobs.
#[derive(Debug, Clone)]
pub struct BenchRigAdapter {
    pub path: PathBuf,
    /// knob -> (min, max)
    pub limits: BTreeMap<String, (u64, u64)>,
}

impl BenchRigAdapter {
    pub fn standard(path: PathBuf) -> Self {
        let limits = [
            ("draw_calls_per_frame", (1, 1_000_000)),
            ("fragment_cost_units", (0, 10_000)),
            ("texture_bandwidth_mib_per_frame", (0, 1_000_000)),
            ("vram_footprint_mib", (0, 1_048_576)),
            ("cpu_work_microseconds_per_frame", (0, 1_000_000)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        Self { path, limits }
    }

    fn parse(b: &[u8]) -> Result<serde_json::Map<String, Value>, SettingsError> {
        match serde_json::from_slice::<Value>(b).map_err(|e| SettingsError::Parse(e.to_string()))? {
            Value::Object(m) => Ok(m),
            _ => Err(SettingsError::Parse("not a JSON object".into())),
        }
    }

    fn check(&self, key: &str, v: &Value) -> Result<(), SettingsError> {
        let (lo, hi) = *self
            .limits
            .get(key)
            .ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
        match v.as_u64() {
            Some(n) if (lo..=hi).contains(&n) => Ok(()),
            _ => Err(SettingsError::BadValue {
                key: key.into(),
                value: v.to_string(),
            }),
        }
    }
}

impl SettingsAdapter for BenchRigAdapter {
    fn id(&self) -> &'static str {
        "bench-rig"
    }
    fn detect(&self) -> Result<Option<SettingsLocation>, SettingsError> {
        Ok(self.path.is_file().then(|| SettingsLocation {
            path: self.path.display().to_string(),
        }))
    }
    fn read(&self, at: &SettingsLocation) -> Result<SettingsDocument, SettingsError> {
        let bytes = read_capped(Path::new(&at.path))?;
        let m = Self::parse(&bytes)?;
        let values = m
            .iter()
            .filter(|(k, _)| self.limits.contains_key(*k))
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect();
        Ok(SettingsDocument {
            original_bytes: bytes,
            values,
        })
    }
    fn patch(
        &self,
        doc: &SettingsDocument,
        changes: &[SettingsChange],
    ) -> Result<Vec<u8>, SettingsError> {
        let mut m = Self::parse(&doc.original_bytes)?;
        for c in changes {
            let v: Value =
                c.value
                    .parse::<u64>()
                    .map(Value::from)
                    .map_err(|_| SettingsError::BadValue {
                        key: c.key.clone(),
                        value: c.value.clone(),
                    })?;
            self.check(&c.key, &v)?;
            m.insert(c.key.clone(), v);
        }
        let mut out = serde_json::to_vec_pretty(&Value::Object(m))
            .map_err(|e| SettingsError::Parse(e.to_string()))?;
        out.push(b'\n');
        Ok(out)
    }
    fn schema(&self) -> Vec<SettingsKey> {
        self.limits.keys().cloned().collect()
    }
    fn backup(&self, at: &SettingsLocation) -> Result<Vec<u8>, SettingsError> {
        read_capped(Path::new(&at.path))
    }
    fn restore(&self, at: &SettingsLocation, original: &[u8]) -> Result<(), SettingsError> {
        write_atomic(Path::new(&at.path), original)
    }
    fn validate_transition(&self, current: &[u8], next: &[u8]) -> Result<(), SettingsError> {
        let (a, b) = (Self::parse(current)?, Self::parse(next)?);
        let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        for k in keys {
            if a.get(k) != b.get(k) {
                self.check(k, b.get(k).unwrap_or(&Value::Null))?;
            }
        }
        Ok(())
    }
}

/// Journaled whole-file settings write. Target = the detected file path.
/// State: `{"present":false}` or `{"present":true,"hex":"..."}`.
pub struct SettingsFileActuator {
    pub adapter: Box<dyn SettingsAdapter + Send>,
}

impl std::fmt::Debug for SettingsFileActuator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SettingsFileActuator({})", self.adapter.id())
    }
}

impl SettingsFileActuator {
    pub const ID: &'static str = "settings.file";

    pub fn state(bytes: Option<&[u8]>) -> StateSnapshot {
        StateSnapshot(match bytes {
            Some(b) => json!({"present": true, "hex": hex::encode(b)}),
            None => json!({"present": false}),
        })
    }

    fn bytes(s: &StateSnapshot) -> Result<Option<Vec<u8>>, ActuatorError> {
        match s.0.get("present").and_then(Value::as_bool) {
            Some(false) => Ok(None),
            Some(true) => {
                s.0.get("hex")
                    .and_then(Value::as_str)
                    .and_then(|h| hex::decode(h).ok())
                    .map(Some)
                    .ok_or_else(|| ActuatorError::BadState("bad hex".into()))
            }
            None => Err(ActuatorError::BadState("missing present".into())),
        }
    }

    fn location(&self, t: &Target) -> Result<SettingsLocation, ActuatorError> {
        match self.adapter.detect() {
            Ok(Some(loc)) if loc.path == t.0 => Ok(loc),
            _ => Err(ActuatorError::BadTarget(format!(
                "{} is not the file detected by {}",
                t.0,
                self.adapter.id()
            ))),
        }
    }
}

impl Actuator for SettingsFileActuator {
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
    fn describe(&self, t: &Target, _: &StateSnapshot) -> Result<ActionDescriptor, ActuatorError> {
        Ok(ActionDescriptor {
            class: ActionClass::GameSettingsFile { path: t.0.clone() },
            reversible: true,
        })
    }
    fn preconditions(
        &self,
        t: &Target,
        intended: &StateSnapshot,
        _: &ActuationContext<'_>,
    ) -> Result<(), String> {
        let loc = self.location(t).map_err(|e| e.to_string())?;
        let next = Self::bytes(intended)
            .map_err(|e| e.to_string())?
            .ok_or("settings files are never deleted")?;
        let cur = self.adapter.backup(&loc).map_err(|e| e.to_string())?;
        self.adapter
            .validate_transition(&cur, &next)
            .map_err(|e| e.to_string())
    }
    fn snapshot(&self, t: &Target) -> Result<StateSnapshot, ActuatorError> {
        let p = Path::new(&t.0);
        if !p.exists() {
            return Ok(Self::state(None));
        }
        let b = read_capped(p).map_err(|e| ActuatorError::Platform(e.to_string()))?;
        Ok(Self::state(Some(&b)))
    }
    fn apply(&mut self, t: &Target, intended: &StateSnapshot) -> Result<(), ActuatorError> {
        match Self::bytes(intended)? {
            Some(b) => write_atomic(Path::new(&t.0), &b)
                .map_err(|e| ActuatorError::Platform(e.to_string())),
            None => Err(ActuatorError::BadState("deletion not supported".into())),
        }
    }
    fn revert(&mut self, t: &Target, prior: &StateSnapshot) -> Result<(), ActuatorError> {
        match Self::bytes(prior)? {
            Some(b) => write_atomic(Path::new(&t.0), &b)
                .map_err(|e| ActuatorError::Platform(e.to_string())),
            None => std::fs::remove_file(&t.0)
                .or_else(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        Ok(())
                    } else {
                        Err(e)
                    }
                })
                .map_err(|e| ActuatorError::Platform(e.to_string())),
        }
    }
}
