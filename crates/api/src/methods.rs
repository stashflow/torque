/// Methods of API v1. `available_from` lets later phases add methods without
/// breaking clients; `implemented` is false until a phase wires a handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    SessionHello,
    ServiceGetState,
    CapabilitiesGet,
    LedgerList,
    TxnRevert,
    UndoEverything,
    SafeModeExit,
    EventsSubscribe,
    RigScan,
    ChangeApply,
    ExperimentRun,
    CleanPreview,
    CleanQuarantine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodCatalogEntry {
    pub method: Method,
    pub name: &'static str,
    /// Changes system state (requires the elevated-caller ACL path).
    pub mutating: bool,
    /// API minor version that introduced the method (major is 1).
    pub since_minor: u16,
    pub summary: &'static str,
}

pub const METHOD_CATALOG: &[MethodCatalogEntry] = &[
    MethodCatalogEntry {
        method: Method::SessionHello,
        name: "session.hello",
        mutating: false,
        since_minor: 0,
        summary: "Version negotiation; must be the first call on a connection.",
    },
    MethodCatalogEntry {
        method: Method::ServiceGetState,
        name: "service.get_state",
        mutating: false,
        since_minor: 0,
        summary: "Service state: safe mode, open session, active transaction count.",
    },
    MethodCatalogEntry {
        method: Method::CapabilitiesGet,
        name: "capabilities.get",
        mutating: false,
        since_minor: 0,
        summary: "The CapabilityMap, with per-fact source (detected/simulated/owner).",
    },
    MethodCatalogEntry {
        method: Method::LedgerList,
        name: "ledger.list",
        mutating: false,
        since_minor: 0,
        summary: "Change Ledger entries derived from the journal (what, when, why, undo).",
    },
    MethodCatalogEntry {
        method: Method::TxnRevert,
        name: "txn.revert",
        mutating: true,
        since_minor: 0,
        summary: "Revert one active transaction by undo_token.",
    },
    MethodCatalogEntry {
        method: Method::UndoEverything,
        name: "undo.everything",
        mutating: true,
        since_minor: 0,
        summary: "Revert all active transactions newest-first; returns failures.",
    },
    MethodCatalogEntry {
        method: Method::SafeModeExit,
        name: "safe_mode.exit",
        mutating: true,
        since_minor: 0,
        summary: "User re-enables optimizations after Safe Mode.",
    },
    MethodCatalogEntry {
        method: Method::EventsSubscribe,
        name: "events.subscribe",
        mutating: false,
        since_minor: 0,
        summary: "Start the server-push event stream for this connection.",
    },
    MethodCatalogEntry {
        method: Method::RigScan,
        name: "rig.scan",
        mutating: false,
        since_minor: 1,
        summary: "Run the Rig Doctor audit; streams scan_progress and finding_created events.",
    },
    MethodCatalogEntry {
        method: Method::ChangeApply,
        name: "change.apply",
        mutating: true,
        since_minor: 1,
        summary: "Apply a proposal from a finding through the journaled engine.",
    },
    MethodCatalogEntry {
        method: Method::ExperimentRun,
        name: "experiment.run",
        mutating: true,
        since_minor: 1,
        summary: "Run an A/B Proof experiment; streams experiment events; returns a receipt.",
    },
    MethodCatalogEntry {
        method: Method::CleanPreview,
        name: "clean.preview",
        mutating: false,
        since_minor: 1,
        summary: "Clean Sweep preview (changes nothing).",
    },
    MethodCatalogEntry {
        method: Method::CleanQuarantine,
        name: "clean.quarantine",
        mutating: true,
        since_minor: 1,
        summary: "Quarantine previewed items (journaled, restorable via txn.revert).",
    },
];

impl Method {
    pub fn from_name(name: &str) -> Option<Self> {
        METHOD_CATALOG
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.method)
    }
}
