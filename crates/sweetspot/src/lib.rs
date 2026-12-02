//! Sweet Spot (A3): measured per-setting cost and image-quality loss on this
//! machine, then a Pareto-optimal recommendation applied through the game's
//! own settings files. Nothing is recommended without an A/B receipt.

pub mod adapters;
pub mod ini;
pub mod pareto;
pub mod quality;
