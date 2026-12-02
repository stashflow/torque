//! The closed list of cleanable roots (D2.1 rule 3), from a profile pack:
//! `clean.root.<id>` = {"template": "{temp}", "min_age_days": 7}. Only
//! `verified` roots are scanned; others are reported as skipped.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use torque_profiles::{BuildContext, Lookup, ProfilePack};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootSpec {
    /// Path template with `{var}` placeholders resolved by the platform layer.
    pub template: String,
    pub min_age_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanRoot {
    pub id: String,
    pub path: PathBuf,
    pub min_age_days: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowlist {
    pub roots: Vec<CleanRoot>,
    pub skipped: Vec<(String, String)>,
}

impl Allowlist {
    pub fn from_pack(pack: &ProfilePack, vars: &BTreeMap<String, String>) -> Self {
        let mut a = Self::default();
        let mut ids: Vec<&str> = pack
            .entries
            .iter()
            .map(|e| e.key.as_str())
            .filter(|k| k.starts_with("clean.root."))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            match pack.lookup(id, &BuildContext::default()) {
                Lookup::Verified(v, _) => match serde_json::from_value::<RootSpec>(v.clone()) {
                    Ok(spec) => {
                        let mut s = spec.template.clone();
                        for (k, val) in vars {
                            s = s.replace(&format!("{{{k}}}"), val);
                        }
                        if s.contains('{') {
                            a.skipped
                                .push((id.into(), format!("unresolved placeholder in {s}")));
                        } else {
                            a.roots.push(CleanRoot {
                                id: id.into(),
                                path: PathBuf::from(s),
                                min_age_days: spec.min_age_days,
                            });
                        }
                    }
                    Err(e) => a.skipped.push((id.into(), format!("malformed: {e}"))),
                },
                Lookup::Unverified(..) => a.skipped.push((id.into(), "unverified location".into())),
                Lookup::Unset { missing } => {
                    a.skipped.push((id.into(), format!("unset: {missing}")))
                }
                Lookup::NotApplicable => a.skipped.push((id.into(), "not applicable".into())),
            }
        }
        a
    }
}
