#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use torque_policy::*;

fn act(class: ActionClass) -> ActionDescriptor {
    ActionDescriptor {
        class,
        reversible: true,
    }
}

#[test]
fn every_forbidden_class_is_refused_in_every_tier() {
    let forbidden = vec![
        ActionClass::SecurityProtectionChange { what: "x".into() },
        ActionClass::WindowsUpdateChange,
        ActionClass::SystemRestoreConfiguration,
        ActionClass::BootConfigurationChange,
        ActionClass::PartitionOrSecureBootOrTpm,
        ActionClass::FirmwareWrite,
        ActionClass::VoltageOrOverclock,
        ActionClass::DriverInstallOrReplace,
        ActionClass::KernelDriverLoad,
        ActionClass::WindowsComponentRemoval,
        ActionClass::HostsFileEdit,
        ActionClass::NetworkInterception,
        ActionClass::RegistryCleaner,
        ActionClass::BulkRegistryDelete,
        ActionClass::DownloadAndExecute,
        ActionClass::HiddenPersistence,
        ActionClass::ProcessInjection {
            target_process: "game.exe".into(),
        },
        ActionClass::ReadOtherProcessMemory {
            target_process: "game.exe".into(),
        },
        ActionClass::WriteHandleToProtectedProcess {
            target_process: "game.exe".into(),
        },
        ActionClass::Keylogging,
        ActionClass::SyntheticInput,
        ActionClass::NonUserScreenCapture,
        ActionClass::GameExecutableModification {
            path: "C:\\g\\g.exe".into(),
        },
        ActionClass::AntiCheatFileModification {
            path: "C:\\g\\ac.sys".into(),
        },
        ActionClass::UserDataDeletion {
            path: "C:\\Users\\u\\Documents".into(),
        },
        ActionClass::IrreversibleChange { what: "x".into() },
        ActionClass::LowerSystemProcessPriority {
            image_name: "lsass.exe".into(),
        },
    ];
    for tier in [
        RequestingTier::Safe,
        RequestingTier::Overlay,
        RequestingTier::Hook,
        RequestingTier::Lab,
    ] {
        for class in &forbidden {
            assert!(
                check(&act(class.clone()), tier).is_err(),
                "{class:?} allowed in {tier:?}"
            );
        }
    }
}

#[test]
fn protected_registry_areas_are_refused_even_as_plain_registry_values() {
    for path in [
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows Defender\DisableAntiSpyware",
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System\EnableLUA",
        r"HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\EnableVirtualizationBasedSecurity",
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate",
        r"HKLM\SYSTEM\CurrentControlSet\Services\wuauserv\Start",
        r"hklm/software/microsoft/windows nt/currentversion/systemrestore/disablesr",
    ] {
        let r = check(
            &act(ActionClass::RegistryValue { path: path.into() }),
            RequestingTier::Safe,
        );
        assert!(
            matches!(r, Err(Violation::ProtectedTarget { .. })),
            "{path}: {r:?}"
        );
    }
}

#[test]
fn ordinary_targets_pass() {
    assert!(check(&act(ActionClass::PowerPlan), RequestingTier::Safe).is_ok());
    assert!(check(
        &act(ActionClass::Simulated {
            key: "power/plan".into()
        }),
        RequestingTier::Safe
    )
    .is_ok());
    assert!(check(
        &act(ActionClass::RegistryValue {
            path: r"HKCU\Software\Example\Setting".into()
        }),
        RequestingTier::Safe
    )
    .is_ok());
    // "vgc" is a whole-component keyword; it must not fire inside other words.
    assert!(screen_target(r"C:\Games\svgcache\settings.ini").is_ok());
    assert!(screen_target(r"C:\Program Files\Riot Vanguard\vgc.exe").is_err());
}

#[test]
fn irreversible_actions_are_refused_except_explicit_purge() {
    let mut a = act(ActionClass::PowerPlan);
    a.reversible = false;
    assert_eq!(
        check(&a, RequestingTier::Safe),
        Err(Violation::Irreversible)
    );
    let purge = ActionDescriptor {
        class: ActionClass::QuarantinePurge {
            quarantine_item: "q/0001".into(),
        },
        reversible: false,
    };
    assert!(check(&purge, RequestingTier::Safe).is_ok());
}

#[test]
fn overlay_classes_need_overlay_tier_and_hook_tier_gets_nothing() {
    assert!(check(&act(ActionClass::OverlayWindow), RequestingTier::Safe).is_err());
    assert!(check(&act(ActionClass::OverlayWindow), RequestingTier::Overlay).is_ok());
    assert!(check(&act(ActionClass::PowerPlan), RequestingTier::Hook).is_err());
}

#[test]
fn torque_never_raises_its_own_priority() {
    let raise = act(ActionClass::ProcessScheduling {
        image_name: "torque-service.exe".into(),
        raise_above_normal: true,
    });
    assert!(check(&raise, RequestingTier::Safe).is_err());
}

#[test]
fn malformed_targets_are_refused() {
    for t in ["", "   ", "a\u{0}b", "line\nbreak"] {
        assert_eq!(screen_target(t), Err(Violation::MalformedTarget));
    }
}

proptest! {
    /// Any target containing a protected keyword in any letter case and with
    /// either slash style is refused.
    #[test]
    fn protected_keywords_survive_case_and_slash_mangling(
        idx in 0usize..PROTECTED_KEYWORDS.len(),
        prefix in "[a-zA-Z]{0,8}",
        upper in proptest::collection::vec(any::<bool>(), 64),
    ) {
        let (kw, _) = PROTECTED_KEYWORDS[idx];
        let mangled: String = kw.chars().zip(upper.iter().cycle())
            .map(|(c, u)| if *u { c.to_ascii_uppercase() } else { c })
            .collect::<String>()
            .replace('\\', "/");
        let target = format!(r"{prefix}\{mangled}\x");
        prop_assert!(screen_target(&target).is_err(), "{target}");
    }

    #[test]
    fn screen_never_panics(s in ".{0,300}") {
        let _ = screen_target(&s);
    }
}

mod copy {
    use torque_policy::claims::*;

    #[test]
    fn clean_sweep_copy_may_not_mention_fps_or_boost() {
        let claims = [Claim::DiskSpaceFreedMeasured];
        assert!(screen_copy("Freed 2.1 GB, measured after purge.", &claims).is_ok());
        assert_eq!(
            screen_copy("Cleaning gives you more FPS", &claims),
            Err(CopyViolation::FpsWithoutRenderedFpsClaim)
        );
        assert_eq!(
            screen_copy("Boost your games!", &claims),
            Err(CopyViolation::BannedPhrase("boost"))
        );
        assert!(screen_copy("1,284 issues found", &claims).is_err());
    }

    #[test]
    fn generated_frames_must_be_labeled() {
        let claims = [Claim::DisplayedFpsGeneratedLabeled];
        assert_eq!(
            screen_copy("120 FPS", &claims),
            Err(CopyViolation::GeneratedFramesUnlabeled)
        );
        assert!(screen_copy("120 FPS displayed (60 rendered + 60 generated)", &claims).is_ok());
        assert!(screen_copy(
            "Rendered FPS +4.1% (95% CI 2.0 to 6.3)",
            &[Claim::RenderedFpsMeasured]
        )
        .is_ok());
    }

    #[test]
    fn claim_names_round_trip() {
        for c in Claim::ALL {
            let s = c.to_string();
            let back: Claim = serde_json::from_value(serde_json::Value::String(s)).unwrap();
            assert_eq!(&back, c);
        }
    }
}
