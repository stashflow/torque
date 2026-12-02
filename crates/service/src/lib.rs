//! The local service (A5, E6, P13). Transport-independent: a [`Session`]
//! consumes newline-delimited JSON-RPC requests and produces response and
//! notification lines. Every session must start with `session.hello`
//! carrying the per-install token (written to a file only the user can
//! read) and a compatible API version. Events produced during a call are
//! pushed as `event` notifications before the response, and every line in
//! and out is appended to a [`timeline::Timeline`] that can be replayed.

pub mod app;
pub mod rpc;
pub mod timeline;

pub use app::SimApp;
pub use rpc::Session;
