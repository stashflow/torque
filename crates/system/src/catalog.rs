//! Registry tweak catalog. Every tweak Torque could write is a catalog entry
//! loaded from a profile pack (`tweak.*` keys, A2.7) with its verification
//! status. The registry actuator writes only `verified` entries.
//!
//! P1/P2 research (docs/SYSTEM.md): no official Microsoft documentation was
//! found for the registry storage of per-app GPU preference, MPO
//! (OverlayTestMode), HAGS (HwSchMode) or "optimizations for windowed
//! games", so the shipped catalog marks all of them `unverified`.

use crate::platform::{RegKey, RegValue};
use serde::{Deserialize, Serialize};
use torque_profiles::{BuildContext, Lookup, ProfilePack};

/// Default power schemes, GUIDs from Microsoft's Win32 metadata
/// (`GUID_MAX_POWER_SAVINGS`, `GUID_TYPICAL_POWER_SAVINGS`,
/// `GUID_MIN_POWER_SAVINGS` in windows 0.101.0 `System/SystemServices`).
pub const SCHEME_POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
pub const SCHEME_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const SCHEME_HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

pub fn scheme_name(guid: &str) -> &'static str {
    match guid.to_ascii_lowercase().as_str() {
        SCHEME_POWER_SAVER => "power_saver",
        SCHEME_BALANCED => "balanced",
        SCHEME_HIGH_PERFORMANCE => "high_performance",
        _ => "custom",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TweakSpec {
    pub key: RegKey,
    pub value: RegValue,
    pub requires_reboot: bool,
    /// Which feature proposes it (e.g. "clean-lane").
    pub feature: String,
    /// What the tweak is believed to do, stated as a hypothesis for A/B Proof.
    pub hypothesis: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tweak {
    pub id: String,
    pub spec: TweakSpec,
    pub verified: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TweakCatalog {
    pub tweaks: Vec<Tweak>,
    /// Entries present but unusable (unset or malformed), with the reason.
    pub skipped: Vec<(String, String)>,
}

impl TweakCatalog {
    pub fn from_pack(pack: &ProfilePack, ctx: &BuildContext) -> Self {
        let mut c = Self::default();
        let mut ids: Vec<&str> = pack
            .entries
            .iter()
            .map(|e| e.key.as_str())
            .filter(|k| k.starts_with("tweak."))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let (value, verified) = match pack.lookup(id, ctx) {
                Lookup::Verified(v, _) => (v, true),
                Lookup::Unverified(v, _) => (v, false),
                Lookup::Unset { missing } => {
                    c.skipped.push((id.to_owned(), format!("unset: {missing}")));
                    continue;
                }
                Lookup::NotApplicable => {
                    c.skipped
                        .push((id.to_owned(), "not applicable to this build".into()));
                    continue;
                }
            };
            match serde_json::from_value::<TweakSpec>(value.clone()) {
                Ok(spec) => c.tweaks.push(Tweak {
                    id: id.to_owned(),
                    spec,
                    verified,
                }),
                Err(e) => c.skipped.push((id.to_owned(), format!("malformed: {e}"))),
            }
        }
        c
    }

    pub fn find(&self, key: &RegKey, value: &RegValue) -> Option<&Tweak> {
        self.tweaks
            .iter()
            .find(|t| &t.spec.key == key && &t.spec.value == value)
    }
}
