//! Queue Zero (A3): keep the render queue near empty. Never raises FPS.
//!
//! * `estimate` — queue depth and latency proxy from PresentMon frames.
//! * `controller` — adaptive frame-cap controller (pure, simulated plant in
//!   `torque_hwsim::sim_queue`).
//! * `actuation` — which cap mechanisms exist on this machine and why each
//!   is unavailable (vendor SDKs license-gated; game frame-limit keys unset).

pub mod actuation;
pub mod controller;
pub mod estimate;
