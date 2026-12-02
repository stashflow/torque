//! Library behind the `torque-dev` CLI, so every command is testable.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use torque_feature::{
    ExtensionPoint, FeatureManifest, IssueKind, ProtectedTitlePolicy, Risk, Stage, TierName,
    ValidationContext,
};
use torque_policy::claims::Claim;
use torque_rules::{Limits, RulePack};

/// Every actuator id the service registers in this build. `check` refuses
/// manifests and rule packs naming anything else. Keep in sync with the
/// service's registry (P2 adds real actuators here).
pub const KNOWN_ACTUATORS: &[&str] = &[
    "sim.setting",
    "registry.value",
    "power.plan",
    "display.refresh",
    "service.quiesce",
    "process.cpu_sets",
    "settings.file",
    "clean.quarantine",
    "startup.run_entry",
];

pub fn known_actuators() -> BTreeSet<String> {
    KNOWN_ACTUATORS.iter().map(|s| (*s).to_owned()).collect()
}

fn parse_tier(s: &str) -> Result<TierName, String> {
    match s {
        "safe" => Ok(TierName::Safe),
        "overlay" => Ok(TierName::Overlay),
        "lab" => Ok(TierName::Lab),
        "hook" => Err("the Hook tier does not ship in v1 (C4.6); refusing to scaffold".into()),
        _ => Err(format!("unknown tier {s:?} (safe|overlay|lab)")),
    }
}

fn parse_risk(s: &str) -> Result<Risk, String> {
    match s {
        "R0" => Ok(Risk::R0),
        "R1" => Ok(Risk::R1),
        "R2" => Ok(Risk::R2),
        "R3" => Err("R3 (injection) does not ship in v1; refusing to scaffold".into()),
        _ => Err(format!("unknown risk {s:?} (R0|R1|R2)")),
    }
}

#[derive(Debug)]
pub struct NewFeature<'a> {
    pub root: &'a Path,
    pub id: &'a str,
    pub tier: &'a str,
    pub risk: &'a str,
}

/// Writes the scaffold. Refuses to overwrite anything. Returns created paths.
pub fn new_feature(req: &NewFeature<'_>) -> Result<Vec<PathBuf>, String> {
    let tier = parse_tier(req.tier)?;
    let risk = parse_risk(req.risk)?;
    let id = req.id;
    let manifest = FeatureManifest {
        id: id.to_owned(),
        name: format!("UNKNOWN: display name for {id}"),
        tier,
        risk,
        matrix_refs: vec![],
        requires: vec![],
        protected_title_policy: if tier == TierName::Safe {
            ProtectedTitlePolicy::Allowed
        } else {
            ProtectedTitlePolicy::OptIn
        },
        extension_points: if risk == Risk::R0 {
            vec![ExtensionPoint::Probe, ExtensionPoint::Analyzer]
        } else {
            vec![
                ExtensionPoint::Probe,
                ExtensionPoint::Analyzer,
                ExtensionPoint::Actuator,
            ]
        },
        actuators: vec![],
        metrics: vec!["UNKNOWN_metric".into()],
        claims_allowed: vec![Claim::DiagnosticOnly],
        rollback_test: if risk == Risk::R0 {
            "n/a (R0)".into()
        } else {
            "UNKNOWN: name the contract test that proves apply-verify-revert".into()
        },
        kill_switch: true,
        lab_protocol: format!("docs/lab/{id}.md"),
        status: Stage::Draft,
        exit_criteria: [
            (
                Stage::Draft,
                "UNKNOWN: spec reviewed; every platform fact listed in UNVERIFIED.md".to_owned(),
            ),
            (
                Stage::Simulated,
                "UNKNOWN: D3.6 contract suite passes in hwsim".to_owned(),
            ),
            (
                Stage::Lab,
                "UNKNOWN: LAB receipts on the owner's hardware class".to_owned(),
            ),
            (
                Stage::Beta,
                "UNKNOWN: beta revert/regression rates below thresholds".to_owned(),
            ),
        ]
        .into(),
        demotion: Default::default(),
    };
    // The generated manifest must at least parse and carry no forbidden
    // tier/risk; remaining UNKNOWN fields are reported by `check`.
    let ctx = ValidationContext::default();
    if manifest
        .validate(&ctx)
        .iter()
        .any(|i| i.field == "id" && i.kind == IssueKind::Error)
    {
        return Err(format!(
            "{id:?} is not a valid feature id (lowercase kebab-case)"
        ));
    }
    let dir = req.root.join("features").join(id);
    let lab = req.root.join("docs/lab").join(format!("{id}.md"));
    let files: Vec<(PathBuf, String)> = vec![
        (
            dir.join("feature.yaml"),
            format!(
                "# Scaffolded by torque-dev. Replace every UNKNOWN before leaving draft;\n# `torque-dev check` lists what is still missing.\n{}",
                manifest.to_yaml()?
            ),
        ),
        (
            dir.join("rules.json"),
            format!("{{\n  \"schema_version\": 1,\n  \"pack_id\": \"{id}\",\n  \"pack_version\": 1,\n  \"rules\": []\n}}\n"),
        ),
        (dir.join("probe_stub.rs"), probe_stub(id)),
        (dir.join("contract_test_stub.rs"), contract_stub(id, risk)),
        (dir.join("README.md"), readme(id)),
        (lab, lab_doc(id)),
    ];
    for (path, _) in &files {
        if path.exists() {
            return Err(format!(
                "{} already exists; refusing to overwrite",
                path.display()
            ));
        }
    }
    for (path, body) in &files {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, body).map_err(|e| e.to_string())?;
    }
    Ok(files.into_iter().map(|(p, _)| p).collect())
}

fn type_name(id: &str) -> String {
    id.split('-')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

pub fn probe_stub(id: &str) -> String {
    let ty = type_name(id);
    format!(
        r#"// Scaffolded Probe for `{id}`. Until each platform fact is verified (and
// listed in docs/UNVERIFIED.md), the probe reports it as Unknown, which keeps
// every dependent rule from firing (fail closed). Replace each UNKNOWN only
// with an API checked against official documentation.

pub struct {ty}Probe;

impl torque_feature::Probe for {ty}Probe {{
    fn id(&self) -> &'static str {{
        "{id}"
    }}

    fn required_capabilities(&self) -> Vec<torque_capability::Capability> {{
        Vec::new()
    }}

    fn safe_while_gaming(&self) -> bool {{
        false
    }}

    fn provides(&self) -> Vec<String> {{
        vec!["{id}.example_fact".into()]
    }}

    fn collect(&mut self) -> Result<Vec<(String, torque_rules::FactValue)>, torque_feature::ProbeError> {{
        // UNKNOWN: platform API for `{id}.example_fact` not yet verified.
        Ok(self.provides().into_iter().map(|k| (k, torque_rules::FactValue::Unknown)).collect())
    }}
}}
"#
    )
}

fn contract_stub(id: &str, risk: Risk) -> String {
    if risk == Risk::R0 {
        return format!(
            "// `{id}` is R0 (read-only): no actuator contract applies. Wire its rule\n// pack into torque_contract::run_rule_pack_contract with sample facts.\ncompile_error!(\"UNKNOWN: add sample facts for the {id} rule-pack contract\");\n"
        );
    }
    format!(
        r#"// Contract-test wiring for `{id}`. Move into a crate's tests/ directory,
// implement ContractWorld for the world the actuator acts on, and list sample
// and forbidden changes. The compile_error! below makes an unfinished copy
// fail loudly instead of passing vacuously.
compile_error!("UNKNOWN: implement ContractWorld and the ActuatorContractSpec for {id}");

// #[test]
// fn {snake}_passes_the_d3_6_contract() {{
//     torque_contract::run_actuator_contract::<YourWorld>(&torque_contract::ActuatorContractSpec {{
//         actuator_id: "UNKNOWN".into(),
//         sample_changes: vec![/* UNKNOWN */],
//         forbidden_changes: vec![/* UNKNOWN: at least one Never-list change */],
//     }})
//     .assert_passed();
// }}
"#,
        snake = id.replace('-', "_")
    )
}

fn readme(id: &str) -> String {
    format!(
        "# {id}\n\nScaffolded by `torque-dev new-feature`. Status: draft.\n\n## Before leaving draft\n\n1. Fill every `UNKNOWN` in `feature.yaml`; `torque-dev check` must report no errors.\n2. List every platform fact the probe or actuator relies on in `docs/UNVERIFIED.md`.\n3. Write rules in `rules.json` (see `docs/RULES.md`).\n4. Wire `contract_test_stub.rs` into a crate's tests and make it pass.\n5. Write the lab protocol in `docs/lab/{id}.md`.\n6. Run `torque-dev claims` to refresh `docs/CLAIMS.md`.\n"
    )
}

fn lab_doc(id: &str) -> String {
    format!(
        "# Lab protocol: {id}\n\nUNKNOWN: exact steps the owner runs on real hardware, which hardware class,\nand what output to paste back. Nothing about this feature is LAB-VERIFIED\nuntil the owner reports that output.\n"
    )
}

/// Result of `check` for one feature directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckIssue {
    pub feature: String,
    pub severity: IssueKind,
    pub message: String,
}

fn feature_dirs(root: &Path) -> Result<Vec<PathBuf>, String> {
    let dir = root.join("features");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("feature.yaml").is_file())
        .collect();
    out.sort();
    Ok(out)
}

/// A feature directory and its parsed manifest (or the parse error).
type LoadedManifest = (PathBuf, Result<FeatureManifest, String>);

fn load_manifests(root: &Path) -> Result<Vec<LoadedManifest>, String> {
    Ok(feature_dirs(root)?
        .into_iter()
        .map(|d| {
            let m = fs::read_to_string(d.join("feature.yaml"))
                .map_err(|e| e.to_string())
                .and_then(|t| FeatureManifest::from_yaml(&t));
            (d, m)
        })
        .collect())
}

/// Validates every manifest and rule pack, and that docs/CLAIMS.md is current.
pub fn check(root: &Path) -> Result<Vec<CheckIssue>, String> {
    let mut issues = Vec::new();
    let known = known_actuators();
    for (dir, manifest) in load_manifests(root)? {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let err = |message: String| CheckIssue {
            feature: name.clone(),
            severity: IssueKind::Error,
            message,
        };
        let m = match manifest {
            Ok(m) => m,
            Err(e) => {
                issues.push(err(format!("feature.yaml: {e}")));
                continue;
            }
        };
        if m.id != name {
            issues.push(err(format!(
                "id {:?} does not match directory {name:?}",
                m.id
            )));
        }
        let ctx = ValidationContext {
            known_actuators: known.clone(),
            existing_paths: [m.lab_protocol.clone()]
                .into_iter()
                .filter(|p| root.join(p).is_file())
                .collect(),
        };
        for i in m.validate(&ctx) {
            issues.push(CheckIssue {
                feature: name.clone(),
                severity: i.kind,
                message: format!("{}: {}", i.field, i.message),
            });
        }
        let yaml = fs::read_to_string(dir.join("feature.yaml")).unwrap_or_default();
        if yaml.contains("UNKNOWN") && m.status > Stage::Draft {
            issues.push(err("UNKNOWN markers remain but status is past draft".into()));
        }
        let rules_path = dir.join("rules.json");
        if rules_path.is_file() {
            let parsed = fs::read(&rules_path)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<RulePack>(&b).map_err(|e| e.to_string()))
                .and_then(|p| {
                    p.compile(&known, &Limits::default())
                        .map_err(|e| e.to_string())
                });
            match parsed {
                Err(e) => issues.push(err(format!("rules.json: {e}"))),
                Ok(c) => {
                    for r in &c.pack.rules {
                        if r.feature_id != m.id {
                            issues.push(err(format!(
                                "rule {} belongs to feature {:?}",
                                r.id, r.feature_id
                            )));
                        }
                        if let Some(extra) = r
                            .finding
                            .claims_allowed
                            .iter()
                            .find(|cl| !m.claims_allowed.contains(cl))
                        {
                            issues.push(err(format!(
                                "rule {} claims {extra} which the manifest does not allow",
                                r.id
                            )));
                        }
                    }
                }
            }
        }
    }
    let expected = render_claims(root)?;
    let actual = fs::read_to_string(root.join("docs/CLAIMS.md")).unwrap_or_default();
    if expected != actual {
        issues.push(CheckIssue {
            feature: "*".into(),
            severity: IssueKind::Error,
            message: "docs/CLAIMS.md is out of date; run `torque-dev claims`".into(),
        });
    }
    Ok(issues)
}

/// The claims registry: what each feature may claim, generated from manifests.
pub fn render_claims(root: &Path) -> Result<String, String> {
    let mut out = String::from(
        "# Claims registry\n\nGenerated by `torque-dev claims` from `features/*/feature.yaml`. Do not edit\nby hand; CI fails when it is stale. A feature's UI and marketing copy may claim\nnothing beyond its row (A7.5, D3.1), and copy is screened by\n`torque_policy::claims::screen_copy`.\n\n| Feature | Tier | Risk | Stage | claims_allowed |\n|---|---|---|---|---|\n",
    );
    for (dir, m) in load_manifests(root)? {
        match m {
            Ok(m) => {
                let claims: Vec<String> =
                    m.claims_allowed.iter().map(ToString::to_string).collect();
                let _ = writeln!(
                    out,
                    "| `{}` | {:?} | {:?} | {:?} | {} |",
                    m.id,
                    m.tier,
                    m.risk,
                    m.status,
                    claims.join(", ")
                );
            }
            Err(_) => {
                let _ = writeln!(out, "| `{}` | invalid manifest | | | |", dir.display());
            }
        }
    }
    Ok(out)
}

pub fn write_claims(root: &Path) -> Result<PathBuf, String> {
    let path = root.join("docs/CLAIMS.md");
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(&path, render_claims(root)?).map_err(|e| e.to_string())?;
    Ok(path)
}
