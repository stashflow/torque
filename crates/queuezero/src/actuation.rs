//! How a frame cap could be applied on this machine, and why each path is
//! or is not available. Queue Zero disables itself when none is available.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "path", rename_all = "snake_case")]
pub enum CapPath {
    /// The game's own frame-rate limit setting via a Sweet Spot adapter.
    GameSetting { title: String },
    /// Vendor driver frame limiter / low-latency mode.
    VendorDriver { vendor: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathStatus {
    pub path: CapPath,
    pub available: bool,
    pub reason: String,
}

/// Inputs the caller knows: whether the game's frame-limit key is verified
/// in a pack, and which vendor SDKs are license-cleared (none are, as of P1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapInputs {
    pub title: Option<String>,
    pub game_frame_limit_key_verified: bool,
    pub cleared_vendor_sdks: Vec<String>,
    pub gpu_vendors: Vec<String>,
}

pub fn cap_paths(i: &CapInputs) -> Vec<PathStatus> {
    let mut out = Vec::new();
    if let Some(t) = &i.title {
        out.push(PathStatus {
            path: CapPath::GameSetting { title: t.clone() },
            available: i.game_frame_limit_key_verified,
            reason: if i.game_frame_limit_key_verified {
                "verified frame-limit key in the game's pack".into()
            } else {
                "frame-limit key unset/unverified in the game's pack".into()
            },
        });
    }
    for v in &i.gpu_vendors {
        let cleared = i.cleared_vendor_sdks.iter().any(|c| c == v);
        out.push(PathStatus {
            path: CapPath::VendorDriver { vendor: v.clone() },
            available: cleared,
            reason: if cleared {
                "vendor SDK license cleared".into()
            } else {
                "vendor SDK license not accepted (THIRD_PARTY.md)".into()
            },
        });
    }
    out
}

pub fn any_available(paths: &[PathStatus]) -> bool {
    paths.iter().any(|p| p.available)
}
