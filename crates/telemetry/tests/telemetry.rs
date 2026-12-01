#![allow(clippy::unwrap_used, clippy::float_cmp)]

use proptest::prelude::*;
use std::io::Cursor;
use std::path::PathBuf;
use torque_telemetry::presentmon::*;
use torque_telemetry::recording::*;
use torque_telemetry::system::*;
use torque_telemetry::{FrameOrigin, FrameRecord};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/presentmon")
            .join(name),
    )
    .unwrap()
}

#[test]
fn default_mode_fixture_parses_with_missing_values_as_none() {
    let cap = parse_all(Cursor::new(fixture("default-mode-2.6.1.synthetic.csv"))).unwrap();
    assert!(cap.rejected.is_empty(), "{:?}", cap.rejected);
    assert_eq!(cap.frames.len(), 3);
    let f0 = &cap.frames[0];
    assert_eq!(f0.process_name, "Game.exe");
    assert_eq!(f0.swap_chain, 0x1A2B_3C4D_5E6F);
    assert_eq!(
        f0.present_mode.as_deref(),
        Some("Hardware: Independent Flip")
    );
    assert_eq!(f0.allows_tearing, Some(true));
    assert_eq!(f0.origin, FrameOrigin::Untracked);
    assert_eq!(f0.ms_between_presents, 16.66667);
    assert_eq!(f0.cpu_busy_ms, Some(4.0));
    assert_eq!(f0.gpu_busy_ms, Some(14.0));
    assert_eq!(f0.gpu_wait_ms, Some(0.0), "a real GPU wait of 0 stays 0");
    assert_eq!(f0.displayed, Some(true));
    assert_eq!(cap.frames[1].cpu_start_ms, 16.7);
    let f2 = &cap.frames[2];
    assert_eq!(
        f2.displayed,
        Some(false),
        "NA in MsUntilDisplayed = not displayed"
    );
    assert_eq!(f2.ms_until_displayed, None);
    assert_eq!(
        f2.cpu_busy_ms, None,
        "CPU metrics written as 0 when missing"
    );
    assert_eq!(f2.ms_between_app_start, None);
    assert_eq!(f2.gpu_busy_ms, None, "-nan(ind) is missing");
}

#[test]
fn frame_type_separates_generated_frames() {
    let cap = parse_all(Cursor::new(fixture("frame-type-2.6.1.synthetic.csv"))).unwrap();
    assert_eq!(cap.frames[0].origin, FrameOrigin::Application);
    assert_eq!(
        cap.frames[1].origin,
        FrameOrigin::Generated("AMD AFMF".into())
    );
    assert_eq!(cap.frames[1].is_rendered(), Some(false));
}

#[test]
fn bad_rows_are_rejected_and_counted_not_fatal() {
    let mut csv = String::from_utf8(fixture("default-mode-2.6.1.synthetic.csv")).unwrap();
    csv.push_str("Game,With,Comma.exe,1,0x1,DXGI,0,0,1,Composed: Flip,0,NA,16,NA,0,0,NA,0,0,0,0,0,0,0,0,NA,NA,NA,NA,NA\n");
    csv.push_str("Game.exe,1,0x1,DXGI,0,0,1,Composed: Flip,0,NA,-1.0,NA,0,0,NA,0,0,0,0,0,0,0,0,NA,NA,NA,NA,NA\n");
    csv.push_str("Game.exe,1,0xZZ,DXGI,0,0,1,Composed: Flip,0,NA,16,NA,0,0,NA,0,0,0,0,0,0,0,0,NA,NA,NA,NA,NA\n");
    csv.push_str("Game.exe,1,0x1,DXGI,0,0,1,Composed: Flip,0,NA,0.0,NA,0,0,NA,0,0,0,0,0,0,0,0,NA,NA,NA,NA,NA\n");
    let cap = parse_all(Cursor::new(csv)).unwrap();
    assert_eq!(cap.frames.len(), 3);
    assert_eq!(cap.rejected.len(), 4);
    assert!(matches!(cap.rejected[0], RowError::FieldCount { .. }));
}

#[test]
fn unsupported_layouts_are_refused() {
    assert!(matches!(
        parse_all(Cursor::new("")),
        Err(HeaderError::Empty)
    ));
    let v2 = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,CPUStartTime,FrameTime,CPUBusy,CPUWait\n";
    assert!(matches!(
        parse_all(Cursor::new(v2)),
        Err(HeaderError::Unsupported(_))
    ));
    let v1 = "Application,ProcessID,SwapChainAddress,Runtime,SyncInterval,PresentFlags,Dropped,TimeInSeconds,MsBetweenPresents\n";
    assert!(matches!(
        parse_all(Cursor::new(v1)),
        Err(HeaderError::Unsupported(_))
    ));
    let no_presents = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,CPUStartTimeInSeconds\n";
    assert_eq!(
        parse_all(Cursor::new(no_presents)).unwrap_err(),
        HeaderError::MissingColumn("MsBetweenPresents")
    );
    let dup = "Application,Application\n";
    assert!(matches!(
        parse_all(Cursor::new(dup)),
        Err(HeaderError::DuplicateColumn(_))
    ));
}

fn request(exe: PathBuf, sha: String) -> CaptureRequest {
    CaptureRequest {
        executable: exe,
        expected_sha256: sha,
        process_name: "Game.exe".into(),
        duration_seconds: 30,
        track_frame_type: false,
    }
}

#[test]
fn runner_arguments_are_exact_and_validated() {
    let r = request("PresentMon.exe".into(), String::new());
    assert_eq!(
        build_args(&r).unwrap(),
        [
            "--process_name",
            "Game.exe",
            "--output_stdout",
            "--no_console_stats",
            "--session_name",
            "TorqueCapture",
            "--stop_existing_session",
            "--timed",
            "30",
            "--terminate_after_timed"
        ]
    );
    let with_ft = CaptureRequest {
        track_frame_type: true,
        ..r.clone()
    };
    assert_eq!(
        build_args(&with_ft).unwrap().last().unwrap(),
        "--track_frame_type"
    );
    for bad in [
        "--etl_file.exe",
        "dir\\Game.exe",
        "Game.dll",
        "",
        "a\"b.exe",
        "C:Game.exe",
    ] {
        assert!(
            build_args(&CaptureRequest {
                process_name: bad.into(),
                ..r.clone()
            })
            .is_err(),
            "{bad:?}"
        );
    }
    assert!(build_args(&CaptureRequest {
        process_name: "My Game.exe".into(),
        ..r.clone()
    })
    .is_ok());
    assert!(build_args(&CaptureRequest {
        duration_seconds: 0,
        ..r.clone()
    })
    .is_err());
}

#[cfg(unix)]
#[test]
fn runner_pins_the_executable_hash_and_parses_stdout() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("out.csv");
    std::fs::write(&csv, fixture("default-mode-2.6.1.synthetic.csv")).unwrap();
    let exe = dir.path().join("fake-presentmon");
    std::fs::write(&exe, format!("#!/bin/sh\ncat '{}'\n", csv.display())).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let sha = sha256_file(&exe).unwrap();
    let cap = run_capture(&request(exe.clone(), sha.clone())).unwrap();
    assert_eq!(cap.frames.len(), 3);
    assert!(matches!(
        run_capture(&request(exe.clone(), "00".repeat(32))),
        Err(RunnerError::HashMismatch { .. })
    ));
    let failing = dir.path().join("failing");
    std::fs::write(&failing, "#!/bin/sh\necho boom >&2\nexit 3\n").unwrap();
    std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).unwrap();
    let sha = sha256_file(&failing).unwrap();
    assert!(
        matches!(run_capture(&request(failing, sha.clone())), Err(RunnerError::Exit { stderr, .. }) if stderr.contains("boom"))
    );
    assert!(matches!(
        run_capture(&request(dir.path().join("missing"), sha.clone())),
        Err(RunnerError::Missing(_))
    ));
}

#[test]
fn cpu_busy_known_answers() {
    let a = CpuTimes {
        idle: 1000,
        kernel: 2000,
        user: 1000,
    };
    // Δidle 300, Δkernel 500 (includes idle), Δuser 500 -> (1000-300)/1000 = 70%.
    let b = CpuTimes {
        idle: 1300,
        kernel: 2500,
        user: 1500,
    };
    assert!((cpu_busy_percent(a, b).unwrap() - 70.0).abs() < 1e-12);
    assert_eq!(cpu_busy_percent(b, a), None);
    assert_eq!(cpu_busy_percent(a, a), None);
    assert_eq!(ac_line_status(0), Some(false));
    assert_eq!(ac_line_status(1), Some(true));
    assert_eq!(ac_line_status(255), None);
}

fn recording() -> Recording {
    let frames = parse_all(Cursor::new(fixture("frame-type-2.6.1.synthetic.csv")))
        .unwrap()
        .frames;
    Recording {
        header: RecordingHeader {
            format: RECORDING_FORMAT.into(),
            provenance: Provenance::Simulated,
            source: "test".into(),
            ground_truth: Some("gpu_bound".into()),
            target_vram: Some(VramReading {
                usage_bytes: 1,
                budget_bytes: 2,
            }),
        },
        frames,
        system: vec![SystemSample {
            at_ms: 5,
            cpu_busy_percent: None,
            memory_available_bytes: Some(9),
            memory_total_bytes: Some(10),
            on_ac_power: None,
        }],
    }
}

#[test]
fn recording_round_trips_exactly() {
    let r = recording();
    let mut buf = Vec::new();
    r.write_to(&mut buf).unwrap();
    let back = Recording::read_from(Cursor::new(&buf)).unwrap();
    assert_eq!(back, r);
    let mut again = Vec::new();
    back.write_to(&mut again).unwrap();
    assert_eq!(again, buf, "byte-identical re-serialization");
}

#[test]
fn recording_header_rules() {
    let mut buf = Vec::new();
    recording().write_to(&mut buf).unwrap();
    let text = String::from_utf8(buf).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    let header = lines[0];
    lines.swap(0, 1);
    assert!(matches!(
        Recording::read_from(Cursor::new(lines.join("\n"))),
        Err(RecordingError::BadHeader)
    ));
    let dup = format!("{header}\n{header}\n");
    assert!(matches!(
        Recording::read_from(Cursor::new(dup)),
        Err(RecordingError::DuplicateHeader(2))
    ));
    let wrong = header.replace(RECORDING_FORMAT, "other-v9");
    assert!(matches!(
        Recording::read_from(Cursor::new(wrong)),
        Err(RecordingError::BadHeader)
    ));
}

proptest! {
    #[test]
    fn arbitrary_rows_never_panic(rows in proptest::collection::vec("[ -~]{0,200}", 0..20)) {
        let header = String::from_utf8(fixture("default-mode-2.6.1.synthetic.csv")).unwrap();
        let header = header.lines().next().unwrap().to_owned();
        let input = format!("{header}\n{}", rows.join("\n"));
        let cap = parse_all(Cursor::new(input)).unwrap();
        for f in &cap.frames {
            let f: &FrameRecord = f;
            prop_assert!(f.ms_between_presents > 0.0 && f.ms_between_presents.is_finite());
        }
    }

    #[test]
    fn arbitrary_headers_never_panic(h in "[ -~]{0,300}") {
        let _ = parse_all(Cursor::new(h));
    }
}

#[test]
fn vendor_adapters_are_gated_by_hardware_and_license() {
    use torque_capability::*;
    use torque_telemetry::gpu::*;
    let gpu = |vendor| GpuInfo {
        vendor,
        name: "x".into(),
        integrated: Fact::unknown("t"),
        dedicated_vram_bytes: Fact::unknown("t"),
        driver_version: Fact::unknown("t"),
        resizable_bar_enabled: Fact::unknown("t"),
    };
    let caps = CapabilityMap {
        gpus: vec![gpu(GpuVendor::Amd)],
        cpu: CpuInfo {
            vendor: CpuVendor::Amd,
            name: "x".into(),
            logical_processors: Fact::unknown("t"),
            hybrid: Fact::unknown("t"),
            ccd_count: Fact::unknown("t"),
            has_stacked_cache: Fact::unknown("t"),
        },
        os_build: Fact::unknown("t"),
        apis: Default::default(),
        vrr_capable_display: Fact::unknown("t"),
        npu_present: Fact::unknown("t"),
        etw_present_events: Fact::unknown("t"),
        on_battery: Fact::unknown("t"),
        platform_apis: Default::default(),
    };
    let st = vendor_adapter_status(&caps);
    assert!(
        matches!(&st[0].availability, AdapterAvailability::LicenseGated { sdk, .. } if sdk.contains("ADLX"))
    );
    assert_eq!(st[1].availability, AdapterAvailability::NotApplicable);
    assert_eq!(st[2].availability, AdapterAvailability::NotApplicable);
    assert!(st
        .iter()
        .all(|s| s.availability != AdapterAvailability::Available));

    let mut scripted = ScriptedGpuTelemetry::new(vec![GpuSample {
        utilization_percent: Some(97.0),
        ..Default::default()
    }]);
    assert_eq!(scripted.sample(5).unwrap().at_ms, 5);
    assert!(scripted.sample(6).is_err());
    assert_eq!(GpuSample::default().temperature_c, None);
}
