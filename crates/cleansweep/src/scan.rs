//! Preview scan (the default mode): lists candidates with evidence, changes
//! nothing. Reports bytes and items only — no "issues" counts (D2.1).

use crate::allowlist::Allowlist;
use crate::paths::{walk, SafeRoot, WalkLimits};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Whether a file is open by another process. Windows: an exclusive open
/// attempt; elsewhere no reliable check exists, so callers supply one.
pub trait InUse {
    fn in_use(&self, p: &Path) -> bool;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ExclusiveOpenCheck;

impl InUse for ExclusiveOpenCheck {
    fn in_use(&self, p: &Path) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // share_mode(0): fails if any other handle is open (documented
            // CreateFile sharing semantics).
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(p)
                .is_err()
        }
        #[cfg(not(windows))]
        {
            std::fs::File::open(p).is_err()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub root_id: String,
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanLimits {
    pub max_items: usize,
    pub max_bytes: u64,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_items: 50_000,
            max_bytes: 64 << 30,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub candidates: Vec<Candidate>,
    pub total_bytes: u64,
    pub skipped_roots: Vec<(String, String)>,
    pub skipped_items: Vec<(PathBuf, String)>,
    pub truncated: bool,
}

pub fn preview(
    allow: &Allowlist,
    now: SystemTime,
    in_use: &dyn InUse,
    limits: ScanLimits,
) -> ScanReport {
    let mut r = ScanReport {
        skipped_roots: allow.skipped.clone(),
        ..ScanReport::default()
    };
    for root in &allow.roots {
        let safe = match SafeRoot::new(&root.path) {
            Ok(s) => s,
            Err(e) => {
                r.skipped_roots.push((root.id.clone(), e.to_string()));
                continue;
            }
        };
        let w = walk(&safe, WalkLimits::default());
        r.truncated |= w.truncated;
        r.skipped_items.extend(w.skipped);
        let min_age = Duration::from_secs(u64::from(root.min_age_days) * 86_400);
        for f in w.files {
            let old_enough = f
                .modified
                .and_then(|m| now.duration_since(m).ok())
                .is_some_and(|age| age >= min_age);
            if !old_enough {
                r.skipped_items.push((
                    f.path,
                    "newer than the minimum age (or time unknown)".into(),
                ));
            } else if in_use.in_use(&f.path) {
                r.skipped_items.push((f.path, "in use".into()));
            } else if r.candidates.len() >= limits.max_items
                || r.total_bytes.saturating_add(f.size) > limits.max_bytes
            {
                r.truncated = true;
                break;
            } else {
                r.total_bytes += f.size;
                r.candidates.push(Candidate {
                    root_id: root.id.clone(),
                    path: f.path,
                    size: f.size,
                });
            }
        }
    }
    r
}

/// D2.1 rule 8: Clean Sweep never runs while a game is running. `running`
/// and `known_games` are image names; comparison is case-insensitive. An
/// unknown process list (`None`) blocks cleaning too (fail closed).
pub fn cleaning_allowed(running: Option<&[String]>, known_games: &[String]) -> Result<(), String> {
    let Some(running) = running else {
        return Err("process list unavailable; not cleaning".into());
    };
    match running
        .iter()
        .find(|r| known_games.iter().any(|g| g.eq_ignore_ascii_case(r)))
    {
        Some(g) => Err(format!(
            "{g} is running; Clean Sweep waits until no game runs"
        )),
        None => Ok(()),
    }
}
