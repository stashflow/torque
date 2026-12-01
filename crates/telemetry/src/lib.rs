//! Telemetry for A/B Proof and Bottleneck Radar (master prompt A8).
//!
//! Frame timing comes from PresentMon (MIT, Intel), the ETW consumer that
//! already implements the DXGI/D3D9/DxgKrnl/DWM present-lifecycle analysis.
//! Torque ingests its CSV output; the column layout here was verified
//! against PresentMon 2.6.1 source (`PresentMon/CsvOutput.cpp`). Integrating
//! the PresentMon SDK/service in-process is P11.
//!
//! Every value that may be missing is an `Option`; a missing value is never
//! represented as 0.

pub mod frame;
pub mod gpu;
pub mod presentmon;
pub mod recording;
pub mod system;
#[cfg(windows)]
pub mod windows_probe;

pub use frame::{FrameOrigin, FrameRecord};
