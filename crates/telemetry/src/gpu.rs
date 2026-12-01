//! GPU telemetry behind one trait. Vendor adapters are optional plug-ins
//! selected by `CapabilityMap` (A5) and, separately, by license clearance:
//! each vendor SDK has its own license that the owner must accept before
//! any code built on it exists (D4). Until then the adapter reports
//! `Unavailable` with the reason, and every reading stays `None`.

use serde::{Deserialize, Serialize};
use torque_capability::{CapabilityMap, GpuVendor};

/// One reading. Every field may be unknown; none defaults to 0.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct GpuSample {
    pub at_ms: u64,
    pub utilization_percent: Option<f64>,
    pub core_clock_mhz: Option<f64>,
    pub memory_clock_mhz: Option<f64>,
    pub temperature_c: Option<f64>,
    pub board_power_w: Option<f64>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
}

pub trait GpuTelemetry {
    fn id(&self) -> &'static str;
    fn sample(&mut self, at_ms: u64) -> Result<GpuSample, String>;
}

/// Why a vendor adapter is not active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AdapterAvailability {
    Available,
    /// No GPU of this vendor on the machine.
    NotApplicable,
    /// The SDK's license has not been accepted by the owner (D4).
    LicenseGated {
        sdk: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VendorAdapterStatus {
    pub vendor: GpuVendor,
    pub sdk: String,
    pub availability: AdapterAvailability,
}

/// License review outcomes recorded in P1 (docs/TELEMETRY.md, THIRD_PARTY.md).
fn license_gate(vendor: GpuVendor) -> Option<(&'static str, &'static str)> {
    match vendor {
        GpuVendor::Amd => Some((
            "AMD ADLX SDK",
            "SDK license (read in P1): headers are Sample Code distributable only in object code, under an end-user license meeting AMD's Schedule B, for use solely with AMD hardware; using the SDK accepts that agreement, which is the owner's decision",
        )),
        GpuVendor::Intel => Some((
            "Intel Graphics Control Library",
            "Intel Software License Agreement (read in P1): use and redistribution solely for use on Intel platforms, with indemnity and Delaware-law terms; needs owner/counsel sign-off",
        )),
        GpuVendor::Nvidia => Some((
            "NVIDIA NVML",
            "license text not yet obtained or read; AVOID until confirmed (D4)",
        )),
        GpuVendor::Other => None,
    }
}

/// Status of every vendor adapter for this machine. Pure.
pub fn vendor_adapter_status(caps: &CapabilityMap) -> Vec<VendorAdapterStatus> {
    [GpuVendor::Amd, GpuVendor::Nvidia, GpuVendor::Intel]
        .into_iter()
        .map(|vendor| {
            let (sdk, reason) = license_gate(vendor).unwrap_or(("none", ""));
            let availability = if !caps.gpus.iter().any(|g| g.vendor == vendor) {
                AdapterAvailability::NotApplicable
            } else {
                AdapterAvailability::LicenseGated {
                    sdk: sdk.to_owned(),
                    reason: reason.to_owned(),
                }
            };
            VendorAdapterStatus {
                vendor,
                sdk: sdk.to_owned(),
                availability,
            }
        })
        .collect()
}

/// Scripted adapter for the simulator and tests.
#[derive(Debug, Clone, Default)]
pub struct ScriptedGpuTelemetry {
    pub samples: Vec<GpuSample>,
    next: usize,
}

impl ScriptedGpuTelemetry {
    pub fn new(samples: Vec<GpuSample>) -> Self {
        Self { samples, next: 0 }
    }
}

impl GpuTelemetry for ScriptedGpuTelemetry {
    fn id(&self) -> &'static str {
        "scripted"
    }

    fn sample(&mut self, at_ms: u64) -> Result<GpuSample, String> {
        let s = self
            .samples
            .get(self.next)
            .copied()
            .ok_or("script exhausted")?;
        self.next += 1;
        Ok(GpuSample { at_ms, ..s })
    }
}
