#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp)]

use proptest::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use torque_actuator::*;
use torque_contract::*;
use torque_feature::{SettingsAdapter, SettingsChange};
use torque_profiles::ProfilePack;
use torque_radar::Bottleneck;
use torque_sweetspot::adapters::*;
use torque_sweetspot::ini::*;
use torque_sweetspot::pareto::*;
use torque_sweetspot::quality::*;

const INI: &str = "\u{feff}[/Script/Engine.GameUserSettings]\r\nbUseVSync=False\r\n; comment stays\r\nFrameRateLimit=0.000000\r\n\r\n[ScalabilityGroups]\r\nsg.ShadowQuality=3\r\nsg.ViewDistanceQuality=2\r\nUnknownLine without equals\r\nsg.ShadowQuality.Extra=1";

#[test]
fn ini_patch_is_byte_exact_outside_the_value() {
    let mut doc = IniDocument::parse(INI.as_bytes()).unwrap();
    assert_eq!(doc.to_bytes(), INI.as_bytes(), "round trip");
    doc.set("ScalabilityGroups", "sg.ShadowQuality", "0")
        .unwrap();
    let out = String::from_utf8(doc.to_bytes()).unwrap();
    assert_eq!(out, INI.replace("sg.ShadowQuality=3", "sg.ShadowQuality=0"));
    assert!(matches!(
        doc.set("ScalabilityGroups", "sg.Missing", "1"),
        Err(IniError::MissingKey { .. })
    ));
    assert!(matches!(
        doc.set("ScalabilityGroups", "sg.ShadowQuality", "1\r\nInjected=1"),
        Err(IniError::BadValue(_))
    ));
    let dup = IniDocument::parse(b"[A]\nk=1\nk=2\n").unwrap();
    assert!(matches!(
        dup.clone().set("A", "k", "3"),
        Err(IniError::AmbiguousKey { .. })
    ));
}

proptest! {
    #[test]
    fn ini_round_trips_arbitrary_text(s in "[ -~\r\n\t]{0,400}") {
        let doc = IniDocument::parse(s.as_bytes()).unwrap();
        prop_assert_eq!(doc.to_bytes(), s.into_bytes());
    }
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn fortnite_adapter_is_inert_while_unset() {
    let pack = ProfilePack::parse(
        &std::fs::read(repo().join("features/sweet-spot/fortnite.pack.json")).unwrap(),
    )
    .unwrap();
    let a = UeIniAdapter::from_pack("fortnite", &pack, &BTreeMap::new());
    assert_eq!(a.detect().unwrap(), None);
    assert!(a.schema().is_empty());
    assert!(a.unset_reason.as_deref().unwrap().contains("unset"));
}

fn verified_pack(path: &str) -> ProfilePack {
    let prov = serde_json::json!({"source": {"kind": "owner_supplied", "artifact": "test fixture"}, "recorded_by": "owner", "recorded_on": "2026-12-01"});
    let applies = serde_json::json!({"title": "testgame", "game_build": null, "driver": null, "os_build": null});
    ProfilePack::parse(&serde_json::to_vec(&serde_json::json!({
        "schema_version": 1, "pack_id": "games.testgame", "pack_version": 1, "description": "test",
        "entries": [
            {"key": "game.testgame.settings_path", "value": {"status": "verified", "value": path}, "provenance": prov, "applies_to": applies},
            {"key": "game.testgame.settings", "value": {"status": "verified", "value": [
                {"name": "shadows", "section": "ScalabilityGroups", "key": "sg.ShadowQuality", "allowed": ["0", "1", "2", "3"], "cost_domain": "gpu"}
            ]}, "provenance": prov, "applies_to": applies}
        ]})).unwrap()).unwrap()
}

#[test]
fn ue_adapter_patches_only_schema_keys_and_validates_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("GameUserSettings.ini");
    std::fs::write(&file, INI).unwrap();
    let vars: BTreeMap<String, String> =
        [("dir".to_owned(), dir.path().display().to_string())].into();
    let a = UeIniAdapter::from_pack(
        "testgame",
        &verified_pack("{dir}/GameUserSettings.ini"),
        &vars,
    );
    let loc = a.detect().unwrap().unwrap();
    let doc = a.read(&loc).unwrap();
    assert_eq!(doc.values["shadows"], "3");
    let next = a
        .patch(
            &doc,
            &[SettingsChange {
                key: "shadows".into(),
                value: "0".into(),
            }],
        )
        .unwrap();
    a.validate_transition(&doc.original_bytes, &next).unwrap();
    assert!(a
        .patch(
            &doc,
            &[SettingsChange {
                key: "shadows".into(),
                value: "9".into()
            }]
        )
        .is_err());
    assert!(a
        .patch(
            &doc,
            &[SettingsChange {
                key: "vsync".into(),
                value: "1".into()
            }]
        )
        .is_err());
    // A transition that also edits a non-schema key is refused.
    let sneaky = String::from_utf8(next.clone())
        .unwrap()
        .replace("bUseVSync=False", "bUseVSync=True");
    assert!(a
        .validate_transition(&doc.original_bytes, sneaky.as_bytes())
        .is_err());
}

fn no_caps() -> torque_capability::CapabilityMap {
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

#[test]
fn settings_file_actuator_passes_the_contract_on_real_files() {
    run_actuator_contract::<SameFileWorld>(&spec_for(&SameFileWorld::path())).assert_passed();
}

/// A world whose file always lives at the same path (recreated per world),
/// so a single spec applies to every fresh world the contract creates.
struct SameFileWorld;

impl SameFileWorld {
    fn path() -> PathBuf {
        std::env::temp_dir()
            .join(format!("torque-sweetspot-contract-{}", std::process::id()))
            .join("scene.json")
    }
}

const SCENE: &[u8] = b"{\n  \"draw_calls_per_frame\": 500,\n  \"fragment_cost_units\": 64\n}\n";

impl ContractWorld for SameFileWorld {
    type State = Vec<u8>;
    fn new_world() -> Self {
        let p = Self::path();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, SCENE).unwrap();
        Self
    }
    fn registry(&self) -> ActuatorRegistry {
        let mut r = ActuatorRegistry::new();
        r.register(Box::new(SettingsFileActuator {
            adapter: Box::new(BenchRigAdapter::standard(Self::path())),
        }))
        .unwrap();
        r
    }
    fn observe(&self) -> Vec<u8> {
        std::fs::read(Self::path()).unwrap()
    }
    fn capabilities(&self) -> torque_capability::CapabilityMap {
        no_caps()
    }
    fn hardware_key(&self) -> String {
        "files".into()
    }
}

fn spec_for(path: &std::path::Path) -> ActuatorContractSpec {
    let adapter = BenchRigAdapter::standard(path.to_path_buf());
    let doc = torque_feature::SettingsDocument {
        original_bytes: SCENE.to_vec(),
        values: Default::default(),
    };
    let patched = |k: &str, v: &str| {
        adapter
            .patch(
                &doc,
                &[SettingsChange {
                    key: k.into(),
                    value: v.into(),
                }],
            )
            .unwrap()
    };
    let t = path.display().to_string();
    let mk = |bytes: Option<Vec<u8>>, target: &str| ChangeRequest {
        actuator_id: SettingsFileActuator::ID.into(),
        target: Target(target.into()),
        intended: SettingsFileActuator::state(bytes.as_deref()),
        why_key: "ledger.sweetspot.setting".into(),
    };
    ActuatorContractSpec {
        actuator_id: SettingsFileActuator::ID.into(),
        sample_changes: vec![
            mk(Some(patched("draw_calls_per_frame", "2000")), &t),
            mk(Some(patched("fragment_cost_units", "8")), &t),
        ],
        forbidden_changes: vec![
            mk(Some(b"{\"draw_calls_per_frame\": 0}".to_vec()), &t),
            mk(Some(b"{\"evil\": 1}".to_vec()), &t),
            mk(None, &t),
            mk(Some(patched("draw_calls_per_frame", "2000")), "/etc/hosts"),
            mk(Some(b"not json".to_vec()), &t),
        ],
    }
}

fn img(f: impl Fn(usize, usize) -> f64) -> LumaImage {
    let (w, h) = (64, 48);
    LumaImage::new(
        w,
        h,
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect(),
    )
    .unwrap()
}

#[test]
fn ssim_known_behaviour() {
    let a = img(|x, y| ((x * 7 + y * 13) % 256) as f64);
    assert!((ssim(&a, &a).unwrap() - 1.0).abs() < 1e-12);
    assert_eq!(perceptual_loss(&a, &a).unwrap(), 0.0);
    let mild = img(|x, y| {
        (((x * 7 + y * 13) % 256) as f64 + if (x + y) % 2 == 0 { 3.0 } else { -3.0 })
            .clamp(0.0, 255.0)
    });
    let heavy = img(|x, y| {
        (((x * 7 + y * 13) % 256) as f64 + if (x + y) % 2 == 0 { 40.0 } else { -40.0 })
            .clamp(0.0, 255.0)
    });
    let (lm, lh) = (
        perceptual_loss(&a, &mild).unwrap(),
        perceptual_loss(&a, &heavy).unwrap(),
    );
    assert!(0.0 < lm && lm < lh, "{lm} {lh}");
    assert!(LumaImage::new(4, 4, vec![0.0; 16]).is_err());
    assert!(LumaImage::new(8, 8, vec![300.0; 64]).is_err());
    assert!(
        perceptual_loss(&a, &img(|_, _| 0.0)).unwrap() > 0.5,
        "blank vs textured is a large loss"
    );
}

fn cand(id: &str, lower: f64, loss: Option<f64>, proven: bool) -> Candidate {
    Candidate {
        id: id.into(),
        levels: BTreeMap::new(),
        gain: Some(Gain {
            mean_pct: lower + 2.0,
            lower_pct: lower,
            upper_pct: lower + 4.0,
            proven,
        }),
        perceptual_loss: loss,
    }
}

#[test]
fn pareto_and_recommendation() {
    let cs = vec![
        cand("a", 2.0, Some(0.01), true),
        cand("b", 6.0, Some(0.05), true),
        cand("c", 5.0, Some(0.08), true), // dominated by b
        cand("d", 12.0, Some(0.30), true),
        cand("e", 20.0, None, true),       // quality unknown
        cand("f", 9.0, Some(0.02), false), // not proven
        Candidate {
            id: "g".into(),
            levels: BTreeMap::new(),
            gain: None,
            perceptual_loss: Some(0.0),
        },
    ];
    let front: Vec<&str> = pareto_front(&cs).iter().map(|c| c.id.as_str()).collect();
    assert!(
        front.contains(&"b")
            && front.contains(&"d")
            && !front.contains(&"c")
            && !front.contains(&"e")
    );
    let r = recommend(&cs, 0.06);
    assert_eq!(r.pick.unwrap().id, "b");
    let reasons: BTreeMap<_, _> = r.excluded.iter().cloned().collect();
    assert_eq!(reasons["e"], "image quality not measured");
    assert_eq!(reasons["f"], "gain not proven");
    assert_eq!(reasons["g"], "no A/B receipt");
    assert_eq!(reasons["d"], "exceeds image-quality budget");
    assert_eq!(
        recommend(&cs, 0.0).pick,
        None,
        "honest: keep current settings"
    );
}

#[test]
fn pruning_follows_the_bottleneck() {
    let d = |name: &str, dom| SettingDef {
        name: name.into(),
        section: "s".into(),
        key: name.into(),
        allowed: vec![],
        cost_domain: dom,
    };
    let defs = vec![
        d("shadows", CostDomain::Gpu),
        d("view_distance", CostDomain::Cpu),
        d("textures", CostDomain::Vram),
        d("preset", CostDomain::Mixed),
    ];
    let names = |b| {
        prune_for_bottleneck(&defs, b)
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(Bottleneck::CpuBound), ["view_distance", "preset"]);
    assert_eq!(
        names(Bottleneck::GpuBound),
        ["shadows", "textures", "preset"]
    );
    assert_eq!(names(Bottleneck::VramBound), ["textures", "preset"]);
    assert!(names(Bottleneck::FrameLimited).is_empty());
    assert_eq!(names(Bottleneck::Undetermined).len(), 4);
}
