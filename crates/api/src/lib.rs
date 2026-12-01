//! Local API schema. The Rust types are the source of truth; `api/` holds the
//! human-readable contract and golden example messages that compatibility
//! tests load. Transport (named pipe + ACL) is specified in
//! `api/LOCAL_API.md` and implemented in P13; nothing here opens a channel.

mod envelope;
mod events;
mod methods;
mod version;

pub use envelope::{ErrorCode, ErrorObject, Notification, Request, RequestId, Response, JSONRPC};
pub use events::{
    ActuatorPhase, CleanPhase, Event, ExperimentPhase, Finding, Progress, ProgressError,
    Provenance, Severity,
};
pub use methods::{Method, MethodCatalogEntry, METHOD_CATALOG};
pub use version::{negotiate, ApiVersion, Negotiation, SERVER_API_VERSION};
