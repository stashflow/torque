//! P2: Rig Doctor, Clean Lane, Quiet Mode, Power Steward and Hybrid Steer
//! actuators over a [`Platform`] abstraction. Every actuator is journaled
//! through `torque_actuator::Engine`, so the policy engine, write-ahead
//! journal, verification and revert all apply.
//!
//! Only documented Windows APIs are implemented for real (power schemes,
//! display modes, services, CPU sets, registry access). Registry *tweaks*
//! come from the [`catalog`]; an entry whose key/value semantics are not
//! documented by Microsoft is `unverified` and the registry actuator refuses
//! it, so Clean Lane toggles built on undocumented keys stay advisory.

pub mod actuators;
pub mod catalog;
pub mod classifier;
pub mod platform;
pub mod playlists;
pub mod quiet;
pub mod rig_doctor;
#[cfg(windows)]
pub mod windows_platform;

pub use platform::{
    DisplayMode, Hive, Platform, PlatformError, ProcessEntry, RegKey, RegValue, ServiceState,
    SharedPlatform,
};
