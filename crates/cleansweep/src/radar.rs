//! Registry Radar and App Radar: read-only reports over entries the caller
//! reads from the registry (startup Run entries, uninstall entries). Never
//! writes or deletes registry data; the only offered action is a reversible
//! disable through Startup Steward (P10).

use std::path::{Path, PathBuf};

/// Extracts the executable path from a command line: a leading quoted path,
/// or the text up to and including the first ".exe".
pub fn executable_of(command: &str) -> Option<PathBuf> {
    let c = command.trim();
    if let Some(rest) = c.strip_prefix('"') {
        return rest
            .split_once('"')
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| !p.as_os_str().is_empty());
    }
    let lower = c.to_ascii_lowercase();
    let end = lower.find(".exe").map(|i| i + 4)?;
    Some(PathBuf::from(&c[..end]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupEntry {
    pub source: String,
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenEntry {
    pub entry: StartupEntry,
    pub missing: Option<PathBuf>,
    pub reason: String,
}

/// Entries whose executable does not exist (or cannot be parsed).
pub fn broken_entries(
    entries: &[StartupEntry],
    exists: &dyn Fn(&Path) -> bool,
) -> Vec<BrokenEntry> {
    entries
        .iter()
        .filter_map(|e| match executable_of(&e.command) {
            None => Some(BrokenEntry {
                entry: e.clone(),
                missing: None,
                reason: "command line not parseable".into(),
            }),
            Some(p) if !exists(&p) => Some(BrokenEntry {
                entry: e.clone(),
                missing: Some(p),
                reason: "target file missing".into(),
            }),
            Some(_) => None,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub publisher: Option<String>,
    /// "YYYYMMDD" as stored in uninstall entries, if present.
    pub install_date: Option<String>,
    pub help_link: Option<String>,
}

/// App Radar: apps sorted oldest-first; no updater, no download.
pub fn inventory(mut apps: Vec<InstalledApp>) -> Vec<InstalledApp> {
    apps.retain(|a| !a.name.trim().is_empty());
    apps.sort_by(|a, b| {
        let key = |x: &InstalledApp| {
            x.install_date
                .clone()
                .filter(|d| d.len() == 8 && d.bytes().all(|c| c.is_ascii_digit()))
        };
        key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
    });
    apps
}
