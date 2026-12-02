//! A/B Proof (master prompt A7): the product's credibility.
//!
//! * `design` — arms, ABBA / randomized block order, warm-up, thermal gate.
//! * `runner` — executes a design against a [`runner::Bench`] (real or
//!   simulated), switching arms only through the caller's journaled change
//!   path, and returns per-run summaries.
//! * `analysis` — paired bootstrap inference per metric, guard metrics,
//!   Holm correction across features, verdicts.
//! * `report` — the only text generator; enforces the claims policy (A7.5).

pub mod analysis;
pub mod design;
pub mod report;
pub mod runner;
