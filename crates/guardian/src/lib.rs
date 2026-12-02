//! Guardian (A6, D1.6, D1.7, D1.9).
//! * `boot` — crash-loop breaker: after N consecutive starts that never
//!   reached "healthy", the service disables itself and requests a full
//!   revert. It never blocks boot: every failure path returns a decision
//!   instead of waiting.
//! * `update` — signed update manifests: offline-root-signed, monotonic,
//!   per-file SHA-256, staged rollout by device bucket, pause and rollback;
//!   nothing outside the manifest is ever executed.

pub mod boot;
pub mod update;
