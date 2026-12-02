//! Crash Coach and Stability Sentinel: map system event records (provider,
//! event id) to causes using a table from a pack (`crash.event_map`), never a
//! hardcoded list: the event ids are platform facts and ship `unverified`
//! until checked (U-P9-2). Findings carry the table's verification status.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use torque_profiles::{BuildContext, Lookup, ProfilePack};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRecord {
    pub provider: String,
    pub event_id: u32,
    pub at_unix_ms: u64,
    /// Image name involved, if any (never a user path).
    pub image: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashCause {
    DriverTimeout,
    ApplicationCrash,
    HardwareErrorCorrected,
    HardwareErrorFatal,
    UnexpectedShutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventMapEntry {
    pub provider: String,
    pub event_id: u32,
    pub cause: CrashCause,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventMap {
    pub entries: Vec<EventMapEntry>,
    pub verified: bool,
}

impl EventMap {
    pub fn from_pack(pack: &ProfilePack) -> Option<Self> {
        let (v, verified) = match pack.lookup("crash.event_map", &BuildContext::default()) {
            Lookup::Verified(v, _) => (v, true),
            Lookup::Unverified(v, _) => (v, false),
            _ => return None,
        };
        Some(Self {
            entries: serde_json::from_value(v.clone()).ok()?,
            verified,
        })
    }

    fn cause(&self, e: &EventRecord) -> Option<CrashCause> {
        self.entries
            .iter()
            .find(|m| m.provider.eq_ignore_ascii_case(&e.provider) && m.event_id == e.event_id)
            .map(|m| m.cause)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrashFinding {
    pub cause: CrashCause,
    pub count: usize,
    pub last_at_unix_ms: u64,
    pub advice_key: String,
    /// False when the event-id table is unverified: shown as "possible".
    pub mapping_verified: bool,
}

fn advice(c: CrashCause) -> &'static str {
    match c {
        CrashCause::DriverTimeout => "advice.crash.driver_timeout",
        CrashCause::ApplicationCrash => "advice.crash.app_crash",
        CrashCause::HardwareErrorCorrected => "advice.stability.corrected_errors",
        CrashCause::HardwareErrorFatal => "advice.stability.fatal_errors",
        CrashCause::UnexpectedShutdown => "advice.crash.unexpected_shutdown",
    }
}

/// Crash Coach: counts per cause in the window [from, to].
pub fn crash_coach(
    events: &[EventRecord],
    map: &EventMap,
    from: u64,
    to: u64,
) -> Vec<CrashFinding> {
    let mut acc: BTreeMap<CrashCause, (usize, u64)> = BTreeMap::new();
    for e in events
        .iter()
        .filter(|e| (from..=to).contains(&e.at_unix_ms))
    {
        if let Some(c) = map.cause(e) {
            let s = acc.entry(c).or_insert((0, 0));
            s.0 += 1;
            s.1 = s.1.max(e.at_unix_ms);
        }
    }
    acc.into_iter()
        .map(|(cause, (count, last))| CrashFinding {
            cause,
            count,
            last_at_unix_ms: last,
            advice_key: advice(cause).into(),
            mapping_verified: map.verified,
        })
        .collect()
}

/// Stability Sentinel: advisory when hardware-error events recur — a pattern
/// that can indicate an unstable overclock or memory profile. Advisory only;
/// Torque never changes BIOS or memory settings.
pub fn stability_sentinel(findings: &[CrashFinding], min_corrected: usize) -> Option<CrashFinding> {
    findings
        .iter()
        .find(|f| {
            f.cause == CrashCause::HardwareErrorFatal
                || (f.cause == CrashCause::HardwareErrorCorrected && f.count >= min_corrected)
        })
        .cloned()
}
