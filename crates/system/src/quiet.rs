//! Quiet Mode lists. The hard denylist always wins; the allowlist is the
//! user's visible, explicit choice (empty by default). Names are compared
//! case-insensitively (service and image names on Windows are
//! case-insensitive).

use std::collections::BTreeSet;

/// Services Quiet Mode must never stop: security, update, and core system
/// services. Names from Windows service short names (U-SYS-3: list
/// completeness unverified; the policy keyword screen is a second layer).
pub const HARD_DENYLIST: &[&str] = &[
    "windefend",
    "wdnissvc",
    "sense",
    "securityhealthservice",
    "wscsvc",
    "mpssvc",
    "bfe",
    "wuauserv",
    "usosvc",
    "bits",
    "dosvc",
    "trustedinstaller",
    "cryptsvc",
    "eventlog",
    "rpcss",
    "dcomlaunch",
    "lsm",
    "samss",
    "winmgmt",
    "plugplay",
    "power",
    "profsvc",
    "schedule",
    "sysmain",
    "audiosrv",
    "audioendpointbuilder",
    "dhcp",
    "dnscache",
    "nsi",
    "netprofm",
    "lanmanworkstation",
    "brokerinfrastructure",
    "systemeventsbroker",
    "coremessagingregistrar",
    "themes",
    "gpsvc",
    "easervice",
    "easyanticheat",
    "easyanticheat_eos",
    "beservice",
    "vgc",
    "vgk",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuietLists {
    allow: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuietDecision {
    Allowed,
    Denylisted,
    NotAllowlisted,
}

impl QuietLists {
    pub fn new<I: IntoIterator<Item = S>, S: AsRef<str>>(user_allowlist: I) -> Self {
        Self {
            allow: user_allowlist
                .into_iter()
                .map(|s| s.as_ref().to_ascii_lowercase())
                .collect(),
        }
    }

    pub fn decide(&self, name: &str) -> QuietDecision {
        let n = name.to_ascii_lowercase();
        if HARD_DENYLIST.contains(&n.as_str()) {
            QuietDecision::Denylisted
        } else if self.allow.contains(&n) {
            QuietDecision::Allowed
        } else {
            QuietDecision::NotAllowlisted
        }
    }

    pub fn allowlist(&self) -> impl Iterator<Item = &String> {
        self.allow.iter()
    }
}
