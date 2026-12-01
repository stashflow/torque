//! Bottleneck Radar (master prompt A6 feature table, A8).
//!
//! A transparent decision procedure over one window of frames. Every
//! threshold comes from a profile pack (`radar.*` keys); none is hardcoded.
//! Unset thresholds make the result `Undetermined`; unverified thresholds
//! are allowed but the result says so. A learned model may replace this only
//! if it beats the rules on held-out data (A8), which `calibration` measures.

pub mod calibration;
mod classify;
mod thresholds;

pub use classify::{classify, Bottleneck, RadarFeatures, RadarInput, RadarResult};
pub use thresholds::{RadarThresholds, ThresholdError, ThresholdStatus, THRESHOLD_KEYS};
