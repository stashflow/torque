//! P12 acceptance: the D2.1 test matrix.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use torque_actuator::*;
use torque_cleansweep::allowlist::*;
use torque_cleansweep::paths::*;
use torque_cleansweep::purge::*;
use torque_cleansweep::quarantine::*;
use torque_cleansweep::radar::*;
use torque_cleansweep::scan::*;
use torque_cleansweep::space_map::*;
use torque_cleansweep::twins::*;
use torque_contract::*;
use torque_profiles::ProfilePack;

struct LockedNames;
impl InUse for LockedNames {
    fn in_use(&self, p: &Path) -> bool {
        p.to_string_lossy().contains("locked")
    }
}

fn old(p: &Path) {
    let f = std::fs::File::options().write(true).open(p).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(30 * 86_400))
        .unwrap();
}

fn tree(base: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![base.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.file_type().is_symlink() {
                out.insert(
                    p.strip_prefix(base).unwrap().to_path_buf(),
                    b"<link>".to_vec(),
                );
            } else if m.is_dir() {
                stack.push(p);
            } else {
                out.insert(
                    p.strip_prefix(base).unwrap().to_path_buf(),
                    std::fs::read(&p).unwrap(),
                );
            }
        }
    }
    out
}

/// base/junk (allowlisted root), base/store (quarantine), base/outside.
fn setup(base: &Path) {
    let _ = std::fs::remove_dir_all(base);
    for d in ["junk/sub", "junk/dxcache", "store", "outside"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    for (f, body) in [
        ("junk/a.tmp", "aaaa"),
        ("junk/sub/b.log", "bbbbbb"),
        ("junk/fresh.tmp", "new"),
        ("junk/locked.tmp", "busy"),
        ("junk/dxcache/shader.bin", "shader"),
        ("outside/secret.txt", "user data"),
    ] {
        std::fs::write(base.join(f), body).unwrap();
    }
    for f in [
        "junk/a.tmp",
        "junk/sub/b.log",
        "junk/locked.tmp",
        "junk/dxcache/shader.bin",
        "outside/secret.txt",
    ] {
        old(&base.join(f));
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("outside"), base.join("junk/escape")).unwrap();
        std::os::unix::fs::symlink(base.join("outside/secret.txt"), base.join("junk/link.tmp"))
            .unwrap();
    }
}

fn base() -> PathBuf {
    std::env::temp_dir().join(format!("torque-cleansweep-{}", std::process::id()))
}

fn allowlist(base: &Path) -> Allowlist {
    let prov = json!({"source": {"kind": "owner_supplied", "artifact": "test"}, "recorded_by": "t", "recorded_on": "2026-12-01"});
    let any = json!({"title": null, "game_build": null, "driver": null, "os_build": null});
    let pack = ProfilePack::parse(&serde_json::to_vec(&json!({
        "schema_version": 1, "pack_id": "clean.roots", "pack_version": 1, "description": "t",
        "entries": [
            {"key": "clean.root.junk", "value": {"status": "verified", "value": {"template": "{base}/junk", "min_age_days": 7}}, "provenance": prov, "applies_to": any},
            {"key": "clean.root.guess", "value": {"status": "unverified", "value": {"template": "{base}/outside", "min_age_days": 7}}, "provenance": prov, "applies_to": any}
        ]})).unwrap()).unwrap();
    Allowlist::from_pack(
        &pack,
        &[("base".to_owned(), base.display().to_string())].into(),
    )
}

#[test]
fn preview_changes_nothing_and_respects_every_rule() {
    let b = base().join("preview");
    setup(&b);
    let before = tree(&b);
    let r = preview(
        &allowlist(&b),
        SystemTime::now(),
        &LockedNames,
        ScanLimits::default(),
    );
    assert_eq!(tree(&b), before, "dry run deletes nothing");
    let names: Vec<String> = r
        .candidates
        .iter()
        .map(|c| c.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["a.tmp", "b.log"]);
    assert_eq!(r.total_bytes, 10);
    let why = |n: &str| {
        r.skipped_items
            .iter()
            .find(|(p, _)| p.to_string_lossy().contains(n))
            .map(|(_, w)| w.clone())
            .unwrap_or_default()
    };
    assert!(why("fresh.tmp").contains("minimum age"));
    assert!(why("locked.tmp").contains("in use"));
    assert!(
        why("dxcache").contains("excluded"),
        "shader caches excluded by default"
    );
    #[cfg(unix)]
    {
        assert!(why("escape").contains("link"));
        assert!(why("link.tmp").contains("link"));
    }
    assert!(r
        .skipped_roots
        .iter()
        .any(|(id, w)| id == "clean.root.guess" && w.contains("unverified")));
}

#[test]
fn volume_roots_system_dirs_and_links_are_refused() {
    for p in ["/", "/etc", "/usr"] {
        assert!(SafeRoot::new(Path::new(p)).is_err(), "{p}");
    }
    let b = base().join("roots");
    setup(&b);
    let root = SafeRoot::new(&b.join("junk")).unwrap();
    assert!(root.contains(&b.join("outside/secret.txt")).is_err());
    assert!(root
        .contains(&b.join("junk/../outside/secret.txt"))
        .is_err());
    #[cfg(unix)]
    {
        assert!(matches!(
            root.contains(&b.join("junk/link.tmp")),
            Err(PathError::Link(_))
        ));
        assert!(SafeRoot::new(&b.join("junk/escape")).is_err());
    }
    assert!(
        excluded(Path::new(r"C:\Windows\SoftwareDistribution\Download\x")).is_some(),
        "Windows Update cache"
    );
    assert!(excluded(Path::new("/home/u/Documents/x")).is_some());
}

/// Contract world at a fixed path so one spec applies to every fresh world.
struct CsWorld;
impl CsWorld {
    fn base() -> PathBuf {
        base().join("contract")
    }
}
impl ContractWorld for CsWorld {
    type State = BTreeMap<PathBuf, Vec<u8>>;
    fn new_world() -> Self {
        setup(&Self::base());
        Self
    }
    fn registry(&self) -> ActuatorRegistry {
        let b = Self::base();
        let mut r = ActuatorRegistry::new();
        r.register(Box::new(QuarantineActuator {
            store: QuarantineStore {
                dir: b.join("store"),
            },
            roots: vec![SafeRoot::new(&b.join("junk")).unwrap()],
            in_use: Arc::new(LockedNames),
        }))
        .unwrap();
        r
    }
    fn observe(&self) -> Self::State {
        tree(&Self::base())
    }
    fn capabilities(&self) -> torque_capability::CapabilityMap {
        torque_hwsim_free_caps()
    }
    fn hardware_key(&self) -> String {
        "fs".into()
    }
}

fn torque_hwsim_free_caps() -> torque_capability::CapabilityMap {
    use torque_capability::*;
    CapabilityMap {
        gpus: vec![],
        cpu: CpuInfo {
            vendor: CpuVendor::Amd,
            name: "t".into(),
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
    }
}

fn sha(s: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(s.as_bytes()))
}

fn q(path: PathBuf, body: &str) -> ChangeRequest {
    ChangeRequest {
        actuator_id: QuarantineActuator::ID.into(),
        target: Target(path.display().to_string()),
        intended: QuarantineActuator::quarantined(&path, &sha(body)),
        why_key: "ledger.clean.quarantine".into(),
    }
}

#[test]
fn quarantine_passes_the_contract_with_byte_identical_restore() {
    let b = CsWorld::base();
    let canon = |p: &str| {
        setup(&b);
        b.canonicalize().unwrap().join(p)
    };
    // Only pushed to under cfg(unix) (symlink case below).
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut forbidden = vec![
        q(canon("outside/secret.txt"), "user data"),
        q(canon("junk/locked.tmp"), "busy"),
        q(canon("junk/dxcache/shader.bin"), "shader"),
        q(canon("junk/a.tmp"), "tampered-since-scan"),
        ChangeRequest {
            intended: StateSnapshot(json!({"at": "original"})),
            ..q(canon("junk/a.tmp"), "aaaa")
        },
    ];
    #[cfg(unix)]
    forbidden.push(q(canon("junk/link.tmp"), "user data"));
    let spec = ActuatorContractSpec {
        actuator_id: QuarantineActuator::ID.into(),
        sample_changes: vec![
            q(canon("junk/a.tmp"), "aaaa"),
            q(canon("junk/sub/b.log"), "bbbbbb"),
        ],
        forbidden_changes: forbidden,
    };
    run_actuator_contract::<CsWorld>(&spec).assert_passed();
}

fn engine_for(
    b: &Path,
) -> (
    Engine<torque_journal::MemStorage>,
    torque_journal::MemStorage,
) {
    let disk = torque_journal::MemStorage::new();
    let mut r = ActuatorRegistry::new();
    r.register(Box::new(QuarantineActuator {
        store: QuarantineStore {
            dir: b.join("store"),
        },
        roots: vec![SafeRoot::new(&b.join("junk")).unwrap()],
        in_use: Arc::new(LockedNames),
    }))
    .unwrap();
    let (mut e, _) = Engine::start(disk.clone(), r, Box::new(FixedClock(1))).unwrap();
    e.begin_session().unwrap();
    (e, disk)
}

#[test]
fn purge_is_explicit_measured_journaled_and_final() {
    let b = base().join("purge");
    setup(&b);
    let bc = b.canonicalize().unwrap();
    let (mut e, _) = engine_for(&bc);
    let caps = torque_hwsim_free_caps();
    let ctx = ActuationContext {
        capabilities: &caps,
        hardware_key: "fs".into(),
        title: None,
        lab_opt_in: false,
    };
    let a = bc.join("junk/a.tmp");
    let ApplyOutcome::Applied { txn_id } = e.apply_change(&q(a.clone(), "aaaa"), &ctx).unwrap()
    else {
        panic!()
    };
    let store = QuarantineStore {
        dir: bc.join("store"),
    };
    assert_eq!(store.items().len(), 1);
    let item = QuarantineStore::item_id(&a);
    assert!(matches!(
        purge(
            &mut e,
            &store,
            &[(txn_id, item.clone())],
            false,
            &VolumeFreeSpace
        ),
        Err(EngineError::Precondition(_))
    ));
    let out = purge(&mut e, &store, &[(txn_id, item)], true, &VolumeFreeSpace).unwrap();
    assert_eq!((out.items, out.bytes_in_quarantine), (1, 4));
    #[cfg(unix)]
    assert!(
        out.freed_measured.is_some(),
        "freed is measured from the volume, not summed"
    );
    assert!(store.items().is_empty());
    // Finalized: Undo Everything has nothing to restore and reports no failure.
    let u = e.undo_everything().unwrap();
    assert!(u.failed.is_empty() && u.restored.is_empty());
    let ledger = torque_journal::ledger::build_ledger(e.journal().records());
    assert_eq!(
        ledger[0].status,
        torque_journal::ledger::LedgerStatus::Finalized
    );
    assert!(!a.exists());
}

#[test]
fn crash_mid_purge_is_detected_and_closed_on_restart() {
    let b = base().join("crashpurge");
    setup(&b);
    let bc = b.canonicalize().unwrap();
    let (mut e, disk) = engine_for(&bc);
    // Simulate a crash inside the purge: the intent is durable, the end is not.
    let desc = torque_policy::ActionDescriptor {
        class: torque_policy::ActionClass::QuarantinePurge {
            quarantine_item: "x".into(),
        },
        reversible: false,
    };
    let _ = e.irreversible(&desc, Tier::Safe, "purge quarantine item x", || {
        panic_free_crash()
    });
    drop(e);
    // Fake the crash window: append only an intent record directly.
    let (mut j, _) = torque_journal::Journal::open(disk.clone()).unwrap();
    j.append(torque_journal::RecordBody::IrreversibleBegin {
        op_id: 99,
        description: "purge quarantine item y".into(),
        at: 2,
    })
    .unwrap();
    drop(j);
    let mut r = ActuatorRegistry::new();
    r.register(Box::new(QuarantineActuator {
        store: QuarantineStore {
            dir: bc.join("store"),
        },
        roots: vec![],
        in_use: Arc::new(LockedNames),
    }))
    .unwrap();
    let (e2, report) = Engine::start(disk, r, Box::new(FixedClock(3))).unwrap();
    assert_eq!(
        report.interrupted_irreversible,
        vec![(99, "purge quarantine item y".into())]
    );
    assert!(
        e2.journal().state().pending_irreversible.is_empty(),
        "closed as interrupted"
    );
    assert!(
        e2.journal().state().orphan_record_seqs.is_empty(),
        "journal consistent"
    );
}

fn panic_free_crash() -> Result<(), String> {
    Err("simulated failure".into())
}

#[test]
fn not_while_gaming_and_claims_are_disk_space_only() {
    let games = vec!["FortniteClient-Win64-Shipping.exe".to_owned()];
    assert!(cleaning_allowed(Some(&["explorer.exe".into()]), &games).is_ok());
    assert!(cleaning_allowed(Some(&["fortniteclient-win64-shipping.EXE".into()]), &games).is_err());
    assert!(cleaning_allowed(None, &games).is_err());
    use torque_policy::claims::{screen_copy, Claim};
    let c = [Claim::DiskSpaceFreedMeasured];
    assert!(screen_copy("Freed 1.2 GB (measured on the volume after purge).", &c).is_ok());
    assert!(screen_copy("Cleaning boosts your FPS", &c).is_err());
    assert!(screen_copy("Speed up your PC", &c).is_err());
    assert!(screen_copy("Clean for more fps", &c).is_err());
}

#[test]
fn no_registry_write_exists_in_clean_sweep() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        for forbidden in [
            "registry_set",
            "RegSetKeyValue",
            "RegDeleteKey",
            "RegistryValue {",
        ] {
            assert!(
                !text.contains(forbidden),
                "{} contains {forbidden}",
                e.path().display()
            );
        }
    }
    let toml =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    assert!(
        !toml.contains("torque-system"),
        "Clean Sweep must not depend on the registry-capable platform"
    );
}

#[test]
fn space_map_twins_and_radars() {
    let b = base().join("twins");
    setup(&b);
    std::fs::write(b.join("outside/copy1.dat"), "same bytes").unwrap();
    std::fs::write(b.join("outside/copy2.dat"), "same bytes").unwrap();
    std::fs::write(b.join("outside/other.dat"), "diff bytes").unwrap();
    let root = SafeRoot::new(&b.join("outside")).unwrap();
    let groups = find_twins(&root, 1);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 2);
    let keep = groups[0].files[0].clone();
    assert_eq!(
        removal_plan(&groups[0], &keep).unwrap(),
        vec![groups[0].files[1].clone()]
    );
    assert!(removal_plan(&groups[0], &PathBuf::from("/nope")).is_err());

    let m = space_map(&SafeRoot::new(&b.join("junk")).unwrap(), 2);
    assert_eq!(m.total, 4 + 6 + 3 + 4);
    assert_eq!(m.largest[0].1, 6);

    assert_eq!(
        executable_of(r#""C:\Program Files\App\app.exe" --min"#),
        Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
    );
    assert_eq!(
        executable_of(r"C:\Tools\tool.EXE /s"),
        Some(PathBuf::from(r"C:\Tools\tool.EXE"))
    );
    assert_eq!(executable_of("rundll32"), None);
    let entries = vec![
        StartupEntry {
            source: "HKCU Run".into(),
            name: "Gone".into(),
            command: r#""C:\gone\gone.exe""#.into(),
        },
        StartupEntry {
            source: "HKCU Run".into(),
            name: "Here".into(),
            command: r"C:\here\here.exe -x".into(),
        },
    ];
    let broken = broken_entries(&entries, &|p| p.to_string_lossy().contains("here"));
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].entry.name, "Gone");
    let inv = inventory(vec![
        InstalledApp {
            name: "B".into(),
            publisher: None,
            install_date: Some("20240101".into()),
            help_link: None,
        },
        InstalledApp {
            name: "A".into(),
            publisher: None,
            install_date: Some("20200101".into()),
            help_link: None,
        },
        InstalledApp {
            name: " ".into(),
            publisher: None,
            install_date: None,
            help_link: None,
        },
    ]);
    assert_eq!(
        inv.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        ["A", "B"]
    );
}

#[test]
fn shipped_roots_pack_scans_only_verified_locations() {
    let pack = ProfilePack::parse(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../features/clean-sweep/roots.pack.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let vars: BTreeMap<String, String> = [
        ("temp".to_owned(), "/tmp/x".to_owned()),
        ("torque_logs".to_owned(), "/var/log/torque".to_owned()),
        ("localappdata".to_owned(), "/l".to_owned()),
    ]
    .into();
    let a = Allowlist::from_pack(&pack, &vars);
    let ids: Vec<&str> = a.roots.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["clean.root.torque_logs", "clean.root.user_temp"]);
    assert_eq!(a.skipped.len(), 4, "{:?}", a.skipped);
}
