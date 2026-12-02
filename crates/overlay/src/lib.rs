//! Overlay tier core (P6). Pure functions only: no capture, no GPU, no
//! process interaction. The capture path and GPU shaders are not written
//! (docs/UNVERIFIED.md U-P6-*).
//!
//! * `scale` — internal render resolution from output size and ratio.
//! * `pacing` — frame-generation display schedule; rendered and displayed
//!   rates stay separate and generated frames are never called FPS gain.
//! * `upscale` — CPU reference upscalers (bilinear, Lanczos-2) used as golden
//!   references for any future GPU implementation.

pub mod pacing;
pub mod scale;
pub mod upscale;
