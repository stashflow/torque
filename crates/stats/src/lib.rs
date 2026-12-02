//! Pure statistics for A/B Proof (master prompt A7). No I/O, no clocks, no
//! global RNG: every random procedure takes an explicit seed so results are
//! reproducible. Formulas are documented in `docs/STATS.md`.

mod frames;
mod inference;
mod rng;

pub use frames::{
    percentile, FrameSummary, FrameTimes, LowDefinition, StatsError, PERCENTILE_METHOD,
};
pub use inference::{
    bootstrap_diff_ci, bootstrap_mean_ci, bootstrap_p_value, holm_adjust, mad_flags,
    paired_analysis, BootstrapConfig, CiMethod, ConfidenceInterval, Direction, HolmResult,
    PairedResult, Verdict,
};
pub use rng::SplitMix64;
