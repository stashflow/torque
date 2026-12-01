//! Capability detection results and feature gating.
//!
//! Every detected fact is a [`Fact`]: either `Known` with its source, or
//! `Unknown` with a reason. There is no default value standing in for
//! "not detected", and unknown facts never satisfy a requirement (fail closed).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Where a known fact came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FactSource {
    /// Read from an OS or vendor API at runtime; `api` names the call.
    Detected { api: String },
    /// Produced by the hardware simulator. Never valid for receipts or marketing.
    Simulated,
    /// Supplied by the owner (e.g. lab protocol answers).
    OwnerSupplied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Fact<T> {
    Known { value: T, source: FactSource },
    Unknown { reason: String },
}

impl<T> Fact<T> {
    pub fn known(value: T, source: FactSource) -> Self {
        Self::Known { value, source }
    }

    pub fn unknown(reason: impl Into<String>) -> Self {
        Self::Unknown {
            reason: reason.into(),
        }
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Known { value, .. } => Some(value),
            Self::Unknown { .. } => None,
        }
    }

    pub fn is_simulated(&self) -> bool {
        matches!(
            self,
            Self::Known {
                source: FactSource::Simulated,
                ..
            }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuVendor {
    Amd,
    Nvidia,
    Intel,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuVendor {
    Amd,
    Intel,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsApi {
    D3d11,
    D3d12,
    Vulkan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub vendor: GpuVendor,
    /// Free-text adapter name as reported; never parsed for decisions.
    pub name: String,
    pub integrated: Fact<bool>,
    pub dedicated_vram_bytes: Fact<u64>,
    pub driver_version: Fact<String>,
    pub resizable_bar_enabled: Fact<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub vendor: CpuVendor,
    pub name: String,
    pub logical_processors: Fact<u32>,
    /// True when the CPU has more than one core efficiency class (P/E cores).
    pub hybrid: Fact<bool>,
    /// Number of core complex dies / last-level-cache domains.
    pub ccd_count: Fact<u32>,
    pub has_stacked_cache: Fact<bool>,
}

/// Snapshot of what this machine can do, built once at startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityMap {
    pub gpus: Vec<GpuInfo>,
    pub cpu: CpuInfo,
    pub os_build: Fact<String>,
    pub apis: BTreeMap<GraphicsApi, Fact<bool>>,
    pub vrr_capable_display: Fact<bool>,
    pub npu_present: Fact<bool>,
    pub etw_present_events: Fact<bool>,
    pub on_battery: Fact<bool>,
    /// Availability of named OS facilities (e.g. `fs_enumerate`,
    /// `shell_recycle_api`), keyed by the names in `KNOWN_PLATFORM_APIS`.
    #[serde(default)]
    pub platform_apis: BTreeMap<String, Fact<bool>>,
}

/// Platform-API capability names a feature manifest may require. Each is
/// probed at startup; an unprobed name is Unknown and fails closed.
pub const KNOWN_PLATFORM_APIS: &[&str] = &["fs_enumerate", "shell_recycle_api"];

/// What a feature may require. Each maps to one decision over the map.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "cap", content = "arg", rename_all = "snake_case")]
pub enum Capability {
    GpuVendorPresent(GpuVendor),
    CpuVendor(CpuVendor),
    IntegratedGpuPresent,
    MultipleGpus,
    ResizableBarEnabled,
    VrrDisplay,
    Npu,
    HybridCpu,
    MultiCcdCpu,
    StackedCacheCpu,
    GraphicsApi(GraphicsApi),
    EtwPresentEvents,
    PlatformApi(String),
}

impl Capability {
    /// Parses the manifest spelling (`requires:` entries in feature.yaml).
    pub fn from_manifest_name(name: &str) -> Option<Self> {
        Some(match name {
            "gpu_amd" => Self::GpuVendorPresent(GpuVendor::Amd),
            "gpu_nvidia" => Self::GpuVendorPresent(GpuVendor::Nvidia),
            "gpu_intel" => Self::GpuVendorPresent(GpuVendor::Intel),
            "cpu_amd" => Self::CpuVendor(CpuVendor::Amd),
            "cpu_intel" => Self::CpuVendor(CpuVendor::Intel),
            "integrated_gpu" => Self::IntegratedGpuPresent,
            "multiple_gpus" => Self::MultipleGpus,
            "resizable_bar" => Self::ResizableBarEnabled,
            "vrr_display" => Self::VrrDisplay,
            "npu" => Self::Npu,
            "hybrid_cpu" => Self::HybridCpu,
            "multi_ccd_cpu" => Self::MultiCcdCpu,
            "stacked_cache_cpu" => Self::StackedCacheCpu,
            "d3d11" => Self::GraphicsApi(GraphicsApi::D3d11),
            "d3d12" => Self::GraphicsApi(GraphicsApi::D3d12),
            "vulkan" => Self::GraphicsApi(GraphicsApi::Vulkan),
            "etw_present_events" => Self::EtwPresentEvents,
            other if KNOWN_PLATFORM_APIS.contains(&other) => Self::PlatformApi(other.to_owned()),
            _ => return None,
        })
    }
}

/// Why a requirement is unmet. Stable codes for the UI and logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum UnmetReason {
    Absent,
    /// The fact could not be determined; fail closed.
    Unknown {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unmet {
    pub capability: Capability,
    pub reason: UnmetReason,
}

fn bool_fact(f: &Fact<bool>) -> Result<(), UnmetReason> {
    match f {
        Fact::Known { value: true, .. } => Ok(()),
        Fact::Known { value: false, .. } => Err(UnmetReason::Absent),
        Fact::Unknown { reason } => Err(UnmetReason::Unknown {
            detail: reason.clone(),
        }),
    }
}

/// Any-of over GPUs: met if one GPU satisfies; unknown if none satisfy and at
/// least one is unknown.
fn any_gpu(gpus: &[GpuInfo], f: impl Fn(&GpuInfo) -> &Fact<bool>) -> Result<(), UnmetReason> {
    let mut unknown = None;
    for g in gpus {
        match bool_fact(f(g)) {
            Ok(()) => return Ok(()),
            Err(UnmetReason::Unknown { detail }) => unknown = Some(detail),
            Err(UnmetReason::Absent) => {}
        }
    }
    Err(
        unknown.map_or(UnmetReason::Absent, |detail| UnmetReason::Unknown {
            detail,
        }),
    )
}

impl CapabilityMap {
    pub fn check(&self, cap: &Capability) -> Result<(), UnmetReason> {
        match cap {
            Capability::GpuVendorPresent(v) => {
                if self.gpus.iter().any(|g| g.vendor == *v) {
                    Ok(())
                } else {
                    Err(UnmetReason::Absent)
                }
            }
            Capability::CpuVendor(v) => {
                if self.cpu.vendor == *v {
                    Ok(())
                } else {
                    Err(UnmetReason::Absent)
                }
            }
            Capability::IntegratedGpuPresent => any_gpu(&self.gpus, |g| &g.integrated),
            Capability::MultipleGpus => {
                if self.gpus.len() > 1 {
                    Ok(())
                } else {
                    Err(UnmetReason::Absent)
                }
            }
            Capability::ResizableBarEnabled => any_gpu(&self.gpus, |g| &g.resizable_bar_enabled),
            Capability::VrrDisplay => bool_fact(&self.vrr_capable_display),
            Capability::Npu => bool_fact(&self.npu_present),
            Capability::HybridCpu => bool_fact(&self.cpu.hybrid),
            Capability::MultiCcdCpu => match &self.cpu.ccd_count {
                Fact::Known { value, .. } if *value > 1 => Ok(()),
                Fact::Known { .. } => Err(UnmetReason::Absent),
                Fact::Unknown { reason } => Err(UnmetReason::Unknown {
                    detail: reason.clone(),
                }),
            },
            Capability::StackedCacheCpu => bool_fact(&self.cpu.has_stacked_cache),
            Capability::GraphicsApi(api) => match self.apis.get(api) {
                Some(f) => bool_fact(f),
                None => Err(UnmetReason::Unknown {
                    detail: "api support not probed".into(),
                }),
            },
            Capability::EtwPresentEvents => bool_fact(&self.etw_present_events),
            Capability::PlatformApi(name) => match self.platform_apis.get(name) {
                Some(f) => bool_fact(f),
                None => Err(UnmetReason::Unknown {
                    detail: format!("platform api {name} not probed"),
                }),
            },
        }
    }

    /// All unmet requirements (empty = satisfied).
    pub fn unmet(&self, required: &[Capability]) -> Vec<Unmet> {
        required
            .iter()
            .filter_map(|c| {
                self.check(c).err().map(|reason| Unmet {
                    capability: c.clone(),
                    reason,
                })
            })
            .collect()
    }

    /// True if any fact in the map came from the simulator.
    pub fn contains_simulated_facts(&self) -> bool {
        self.gpus.iter().any(|g| {
            g.integrated.is_simulated()
                || g.dedicated_vram_bytes.is_simulated()
                || g.driver_version.is_simulated()
                || g.resizable_bar_enabled.is_simulated()
        }) || self.cpu.hybrid.is_simulated()
            || self.cpu.ccd_count.is_simulated()
            || self.os_build.is_simulated()
            || self.etw_present_events.is_simulated()
    }

    /// Hardware classes this machine belongs to, for verification gating (C5).
    pub fn hardware_classes(&self) -> BTreeSet<HardwareClass> {
        let mut out = BTreeSet::new();
        for g in &self.gpus {
            out.insert(HardwareClass::GpuVendor(g.vendor));
        }
        out.insert(HardwareClass::CpuVendor(self.cpu.vendor));
        if self.check(&Capability::HybridCpu).is_ok() {
            out.insert(HardwareClass::HybridCpu);
        }
        if self.check(&Capability::MultiCcdCpu).is_ok() {
            out.insert(HardwareClass::MultiCcdCpu);
        }
        if self.check(&Capability::IntegratedGpuPresent).is_ok() && self.gpus.len() > 1 {
            out.insert(HardwareClass::HybridGraphics);
        }
        out
    }
}

/// Coarse hardware classes used by the C5 verification matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "class", content = "vendor", rename_all = "snake_case")]
pub enum HardwareClass {
    GpuVendor(GpuVendor),
    CpuVendor(CpuVendor),
    HybridCpu,
    MultiCcdCpu,
    HybridGraphics,
}

/// A feature's declared gate inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureGateSpec {
    pub feature_id: String,
    pub requires: Vec<Capability>,
    /// Classes the feature's behavior depends on; every one present on this
    /// machine must be LAB-VERIFIED for the feature to ship enabled.
    pub vendor_sensitive_classes: Vec<HardwareClass>,
    /// Whether an advisory-only (R0) mode exists for unverified hardware.
    pub has_advisory_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum GateDecision {
    Enabled,
    /// "Not yet verified on your hardware class" (C5.1).
    AdvisoryOnly {
        unverified_classes: Vec<HardwareClass>,
    },
    Disabled {
        unmet: Vec<Unmet>,
        unverified_classes: Vec<HardwareClass>,
    },
}

/// Pure gate: capabilities first, then the LAB-VERIFIED ledger. Simulated maps
/// gate exactly like real ones; labeling simulated output is the reporter's job
/// (see [`CapabilityMap::contains_simulated_facts`]).
pub fn evaluate_gate(
    spec: &FeatureGateSpec,
    map: &CapabilityMap,
    lab_verified: &BTreeSet<(String, HardwareClass)>,
) -> GateDecision {
    let unmet = map.unmet(&spec.requires);
    let present = map.hardware_classes();
    let unverified: Vec<HardwareClass> = spec
        .vendor_sensitive_classes
        .iter()
        .filter(|c| present.contains(c))
        .filter(|c| !lab_verified.contains(&(spec.feature_id.clone(), **c)))
        .copied()
        .collect();
    if !unmet.is_empty() {
        return GateDecision::Disabled {
            unmet,
            unverified_classes: unverified,
        };
    }
    if unverified.is_empty() {
        GateDecision::Enabled
    } else if spec.has_advisory_mode {
        GateDecision::AdvisoryOnly {
            unverified_classes: unverified,
        }
    } else {
        GateDecision::Disabled {
            unmet,
            unverified_classes: unverified,
        }
    }
}
