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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodCatalogEntry {
    pub method: Method,
    pub name: &'static str,
    /// Changes system state (requires the elevated-caller ACL path).
    pub mutating: bool,
    pub summary: &'static str,
}

pub const METHOD_CATALOG: &[MethodCatalogEntry] = &[
    MethodCatalogEntry {
        method: Method::SessionHello,
        name: "session.hello",
        mutating: false,
        summary: "Version negotiation; must be the first call on a connection.",
    },
    MethodCatalogEntry {
        method: Method::ServiceGetState,
        name: "service.get_state",
        mutating: false,
        summary: "Service state: safe mode, open session, active transaction count.",
    },
    MethodCatalogEntry {
        method: Method::CapabilitiesGet,
        name: "capabilities.get",
        mutating: false,
        summary: "The CapabilityMap, with per-fact source (detected/simulated/owner).",
    },
    MethodCatalogEntry {
        method: Method::LedgerList,
        name: "ledger.list",
        mutating: false,
        summary: "Change Ledger entries derived from the journal (what, when, why, undo).",
    },
    MethodCatalogEntry {
        method: Method::TxnRevert,
        name: "txn.revert",
        mutating: true,
        summary: "Revert one active transaction by undo_token.",
    },
    MethodCatalogEntry {
        method: Method::UndoEverything,
        name: "undo.everything",
        mutating: true,
        summary: "Revert all active transactions newest-first; returns failures.",
    },
    MethodCatalogEntry {
        method: Method::SafeModeExit,
        name: "safe_mode.exit",
        mutating: true,
        summary: "User re-enables optimizations after Safe Mode.",
    },
    MethodCatalogEntry {
        method: Method::EventsSubscribe,
        name: "events.subscribe",
        mutating: false,
        summary: "Start the server-push event stream for this connection.",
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
