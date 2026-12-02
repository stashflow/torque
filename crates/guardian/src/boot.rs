use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BootRecord {
    /// Starts since the last time the service reported healthy.
    pub consecutive_unhealthy_starts: u32,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootDecision {
    /// Start normally (and call `mark_healthy` once the service is up).
    Start,
    /// Too many failed starts: revert everything, disable optimizations,
    /// stay in diagnostics-only Safe Mode until the user re-enables.
    DisableAndRevert,
    /// Already disabled by an earlier trip; start in Safe Mode only.
    StaySafe,
}

/// Pure decision. `threshold` (N) comes from configuration; it must be ≥ 1.
pub fn decide(rec: BootRecord, threshold: u32) -> (BootRecord, BootDecision) {
    if rec.disabled {
        return (rec, BootDecision::StaySafe);
    }
    let n = rec.consecutive_unhealthy_starts.saturating_add(1);
    if n > threshold.max(1) {
        (
            BootRecord {
                consecutive_unhealthy_starts: n,
                disabled: true,
            },
            BootDecision::DisableAndRevert,
        )
    } else {
        (
            BootRecord {
                consecutive_unhealthy_starts: n,
                disabled: false,
            },
            BootDecision::Start,
        )
    }
}

/// File-backed breaker. A missing or unreadable record counts as a fresh
/// start (never blocks boot); writes are atomic (temp + rename).
#[derive(Debug, Clone)]
pub struct BootGuard {
    path: PathBuf,
    threshold: u32,
}

impl BootGuard {
    pub fn new(path: &Path, threshold: u32) -> Self {
        Self {
            path: path.to_path_buf(),
            threshold,
        }
    }

    fn load(&self) -> BootRecord {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn store(&self, r: &BootRecord) {
        let tmp = self.path.with_extension("tmp");
        if let Ok(b) = serde_json::to_vec(r) {
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    /// Call first thing at service start.
    pub fn on_start(&self) -> BootDecision {
        let (r, d) = decide(self.load(), self.threshold);
        self.store(&r);
        d
    }

    /// Call once the service is fully up.
    pub fn mark_healthy(&self) {
        let r = self.load();
        if !r.disabled {
            self.store(&BootRecord {
                consecutive_unhealthy_starts: 0,
                disabled: false,
            });
        }
    }

    /// The user re-enabled optimizations after a trip.
    pub fn user_reenable(&self) {
        self.store(&BootRecord::default());
    }
}
