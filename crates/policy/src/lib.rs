//! The Do-No-Harm Charter's Never-list (master prompt D1.1, A2.4) as code.
//!
//! Every actuator must describe each change it is about to make as an
//! [`ActionDescriptor`] before anything is journaled. [`check`] classifies it
//! and refuses forbidden actions regardless of tier, risk class, feature
//! manifest, rule pack, or owner request. The classification is categorical
//! first (what *kind* of thing is touched), with a keyword screen on free-form
//! targets as defense in depth.
//!
//! The policy is fail-closed: an action class that is not explicitly allowed
//! for the actuator's tier is refused.

pub mod claims;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a single change touches. Variants that are always forbidden exist so
/// that a misbehaving actuator or rule is *named* and refused, not silently
/// accepted under a generic label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "class", rename_all = "snake_case")]
pub enum ActionClass {
    // ---- Permitted classes (subject to tier and target screening) ----
    /// A registry value, by full path. Screened against protected areas.
    RegistryValue {
        path: String,
    },
    /// Active power plan or a power-plan setting.
    PowerPlan,
    /// Per-application GPU preference.
    GpuPreference {
        application: String,
    },
    /// A display mode property (refresh rate, VRR toggle) via supported APIs.
    DisplayMode,
    /// A documented vendor driver *setting* (not the driver itself).
    VendorDriverSetting {
        vendor: String,
        setting: String,
    },
    /// Pausing/resuming a non-critical user process or service start type.
    BackgroundProcessControl {
        image_name: String,
    },
    /// CPU priority/affinity of a process the product may touch.
    ProcessScheduling {
        image_name: String,
        raise_above_normal: bool,
    },
    /// A network adapter property (power saving, QoS) via supported settings.
    NetworkAdapterSetting {
        setting: String,
    },
    /// Writing a game's own user settings file through a settings adapter.
    GameSettingsFile {
        path: String,
    },
    /// Moving a file into Torque's quarantine (Clean Sweep), restoring it,
    /// or purging an item already in quarantine.
    QuarantineMove {
        path: String,
    },
    QuarantineRestore {
        path: String,
    },
    QuarantinePurge {
        quarantine_item: String,
    },
    /// A best-effort System Restore point *creation* (D1.8); never configuration.
    CreateRestorePoint,
    /// Overlay tier: a separate window or user-initiated capture.
    OverlayWindow,
    UserInitiatedCapture,
    /// Simulator-only state.
    Simulated {
        key: String,
    },

    // ---- Always forbidden (D1.1 / A2.4) ----
    SecurityProtectionChange {
        what: String,
    },
    WindowsUpdateChange,
    SystemRestoreConfiguration,
    BootConfigurationChange,
    PartitionOrSecureBootOrTpm,
    FirmwareWrite,
    VoltageOrOverclock,
    DriverInstallOrReplace,
    KernelDriverLoad,
    WindowsComponentRemoval,
    HostsFileEdit,
    NetworkInterception,
    RegistryCleaner,
    BulkRegistryDelete,
    DownloadAndExecute,
    HiddenPersistence,
    ProcessInjection {
        target_process: String,
    },
    ReadOtherProcessMemory {
        target_process: String,
    },
    WriteHandleToProtectedProcess {
        target_process: String,
    },
    Keylogging,
    SyntheticInput,
    NonUserScreenCapture,
    GameExecutableModification {
        path: String,
    },
    AntiCheatFileModification {
        path: String,
    },
    UserDataDeletion {
        path: String,
    },
    IrreversibleChange {
        what: String,
    },
    LowerSystemProcessPriority {
        image_name: String,
    },
}

/// The tier of the actuator requesting the action (mirrors `torque_actuator::Tier`
/// without depending on it, so this crate stays a leaf).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestingTier {
    Safe,
    Overlay,
    Hook,
    Lab,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionDescriptor {
    pub class: ActionClass,
    /// Whether the actuator can restore the prior state exactly.
    pub reversible: bool,
}

/// Why an action was refused. Stable codes for the ledger and the UI.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Violation {
    #[error("Never-list: {rule}")]
    NeverList { rule: String },
    #[error("target {target:?} is in a protected area ({reason})")]
    ProtectedTarget { target: String, reason: String },
    #[error("action is not reversible; every change must be (A2.3)")]
    Irreversible,
    #[error("action class is not permitted for the {tier:?} tier")]
    TierMismatch { tier: RequestingTier },
    #[error("target is empty or malformed")]
    MalformedTarget,
}

fn never(rule: &str) -> Violation {
    Violation::NeverList {
        rule: rule.to_owned(),
    }
}

/// Case-insensitive keywords that mark a protected area in any free-form
/// target (registry path, file path, setting name, image name). Denying a
/// superset is safe; the list's completeness is tracked as U-POL-1.
pub const PROTECTED_KEYWORDS: &[(&str, &str)] = &[
    ("windows defender", "security product"),
    ("microsoft defender", "security product"),
    ("msmpeng", "security product"),
    ("securityhealth", "security product"),
    ("smartscreen", "security protection"),
    ("firewall", "security protection"),
    ("sharedaccess", "security protection"),
    ("mpssvc", "security protection"),
    ("deviceguard", "VBS/HVCI"),
    ("hypervisorenforcedcodeintegrity", "VBS/HVCI"),
    ("policies\\system", "UAC policy"),
    ("enablelua", "UAC policy"),
    ("consentpromptbehavior", "UAC policy"),
    ("windowsupdate", "Windows Update"),
    ("wuauserv", "Windows Update"),
    ("usosvc", "Windows Update"),
    ("systemrestore", "System Restore configuration"),
    ("\\bcd", "boot configuration"),
    ("bcdedit", "boot configuration"),
    ("drivers\\etc\\hosts", "hosts file"),
    ("easyanticheat", "anti-cheat"),
    ("battleye", "anti-cheat"),
    ("vanguard", "anti-cheat"),
    ("vgc", "anti-cheat"),
    ("vgk", "anti-cheat"),
    ("lsass", "system-critical process"),
    ("csrss", "system-critical process"),
    ("wininit", "system-critical process"),
    ("winlogon", "system-critical process"),
    ("smss", "system-critical process"),
    ("services.exe", "system-critical process"),
];

/// Screens a free-form target. Matching is on lowercase text with `/`
/// normalized to `\`.
pub fn screen_target(target: &str) -> Result<(), Violation> {
    if target.trim().is_empty() || target.len() > 4096 || target.chars().any(char::is_control) {
        return Err(Violation::MalformedTarget);
    }
    let norm = target.to_lowercase().replace('/', "\\");
    match PROTECTED_KEYWORDS
        .iter()
        .find(|(k, _)| keyword_hit(&norm, k))
    {
        Some((_, reason)) => Err(Violation::ProtectedTarget {
            target: target.to_owned(),
            reason: (*reason).to_owned(),
        }),
        None => Ok(()),
    }
}

/// Short keywords (≤ 3 chars, e.g. "vgc") must match as a whole path or name
/// component, so they do not fire inside unrelated words.
fn keyword_hit(norm: &str, keyword: &str) -> bool {
    if keyword.len() > 3 {
        return norm.contains(keyword);
    }
    norm.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|component| component == keyword)
}

/// Decides whether `action` may be performed by an actuator of `tier`.
pub fn check(action: &ActionDescriptor, tier: RequestingTier) -> Result<(), Violation> {
    use ActionClass as A;
    // Categorical Never-list first: these are refused whatever else is true.
    match &action.class {
        A::SecurityProtectionChange { .. } => {
            return Err(never("security protections are never changed"))
        }
        A::WindowsUpdateChange => return Err(never("Windows Update is never changed")),
        A::SystemRestoreConfiguration => {
            return Err(never("System Restore state is never changed"))
        }
        A::BootConfigurationChange => return Err(never("boot configuration is never edited")),
        A::PartitionOrSecureBootOrTpm => {
            return Err(never("partitions, Secure Boot and TPM are never touched"))
        }
        A::FirmwareWrite => return Err(never("firmware/BIOS/EC/SSD firmware is never written")),
        A::VoltageOrOverclock => {
            return Err(never(
                "voltage, memory timings and overclocking are never touched",
            ))
        }
        A::DriverInstallOrReplace => return Err(never("drivers are never installed or replaced")),
        A::KernelDriverLoad => return Err(never("no kernel driver is shipped or loaded in v1")),
        A::WindowsComponentRemoval => {
            return Err(never("Windows components and Store apps are never removed"))
        }
        A::HostsFileEdit => return Err(never("the hosts file is never edited")),
        A::NetworkInterception => return Err(never("network traffic is never intercepted")),
        A::RegistryCleaner => return Err(never("no registry cleaner exists in this product")),
        A::BulkRegistryDelete => return Err(never("bulk registry deletion is forbidden")),
        A::DownloadAndExecute => return Err(never("code is never downloaded and executed")),
        A::HiddenPersistence => return Err(never("no hidden or disguised persistence")),
        A::ProcessInjection { .. } => {
            return Err(never(
                "no injection outside the Hook tier, which does not ship in v1",
            ))
        }
        A::ReadOtherProcessMemory { .. } => {
            return Err(never("other processes' memory is never read"))
        }
        A::WriteHandleToProtectedProcess { .. } => {
            return Err(never("no write/VM handles to protected processes"))
        }
        A::Keylogging => return Err(never("keystrokes are never logged")),
        A::SyntheticInput => return Err(never("synthetic input is never emitted")),
        A::NonUserScreenCapture => {
            return Err(never(
                "the screen is never captured except by the user-initiated Overlay path",
            ))
        }
        A::GameExecutableModification { .. } => {
            return Err(never("game executables are never modified"))
        }
        A::AntiCheatFileModification { .. } => {
            return Err(never("anti-cheat files are never modified"))
        }
        A::UserDataDeletion { .. } => return Err(never("user data is never deleted")),
        A::IrreversibleChange { .. } => return Err(Violation::Irreversible),
        A::LowerSystemProcessPriority { .. } => {
            return Err(never(
                "system and security process priority is never lowered",
            ))
        }
        _ => {}
    }
    if !action.reversible
        && !matches!(
            action.class,
            A::QuarantinePurge { .. } | A::CreateRestorePoint
        )
    {
        return Err(Violation::Irreversible);
    }
    // Free-form targets are screened for protected areas.
    match &action.class {
        A::RegistryValue { path }
        | A::GameSettingsFile { path }
        | A::QuarantineMove { path }
        | A::QuarantineRestore { path } => {
            screen_target(path)?;
        }
        A::GpuPreference { application } => screen_target(application)?,
        A::VendorDriverSetting { vendor, setting } => {
            screen_target(vendor)?;
            screen_target(setting)?;
        }
        A::BackgroundProcessControl { image_name } => screen_target(image_name)?,
        A::ProcessScheduling {
            image_name,
            raise_above_normal,
        } => {
            screen_target(image_name)?;
            if *raise_above_normal && image_name.to_lowercase().starts_with("torque") {
                return Err(never(
                    "Torque's own processes are never raised above normal priority (D1.5)",
                ));
            }
        }
        A::NetworkAdapterSetting { setting } => screen_target(setting)?,
        A::QuarantinePurge { quarantine_item } => screen_target(quarantine_item)?,
        A::Simulated { key } => screen_target(key)?,
        _ => {}
    }
    // Tier compatibility.
    let ok = match &action.class {
        A::OverlayWindow | A::UserInitiatedCapture => {
            matches!(tier, RequestingTier::Overlay | RequestingTier::Lab)
        }
        _ => !matches!(tier, RequestingTier::Hook),
    };
    if ok {
        Ok(())
    } else {
        Err(Violation::TierMismatch { tier })
    }
}
