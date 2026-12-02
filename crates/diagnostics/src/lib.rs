//! Diagnostics batch (P9). Everything here is read-only (R0) and pure over
//! inputs supplied by probes, so it is fully testable with simulated traces.

pub mod crash;
pub mod export;
pub mod regression;
pub mod side_panel;
pub mod stutter;
