//! Protected-title classifier (A4). Fail closed: markers can only make a
//! title `Protected`; the absence of markers yields `Unknown` (treated as
//! protected). `NotProtected` comes only from an owner-reviewed profile-pack
//! entry `title.<key>.protection` = "not_protected" with `verified` status.

use torque_actuator::TitleProtection;
use torque_profiles::{BuildContext, Lookup, ProfilePack};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleEvidence<'a> {
    pub title_key: &'a str,
    /// Lowercased file and directory names found under the install root
    /// (bounded listing; no file contents are read).
    pub install_entries: &'a [String],
    /// Lowercased names of running services.
    pub running_services: &'a [String],
}

/// Marker substrings, from a pack (`anticheat.markers`, list of strings).
/// Matching any marker makes the title protected. Over-matching is safe.
pub fn markers_from_pack(pack: &ProfilePack) -> Vec<String> {
    match pack.lookup("anticheat.markers", &BuildContext::default()) {
        Lookup::Verified(v, _) | Lookup::Unverified(v, _) => v
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_ascii_lowercase))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub fn classify_title(
    ev: &TitleEvidence<'_>,
    markers: &[String],
    reviews: &ProfilePack,
) -> TitleProtection {
    let hit = ev
        .install_entries
        .iter()
        .chain(ev.running_services)
        .find_map(|e| {
            markers
                .iter()
                .find(|m| !m.is_empty() && e.contains(m.as_str()))
                .map(|m| (e, m))
        });
    if let Some((entry, marker)) = hit {
        return TitleProtection::Protected {
            evidence: format!("{entry:?} matches anti-cheat marker {marker:?}"),
        };
    }
    let key = format!("title.{}.protection", ev.title_key);
    match reviews.lookup(&key, &BuildContext::default()) {
        Lookup::Verified(v, p) if v.as_str() == Some("not_protected") => {
            TitleProtection::NotProtected {
                evidence: format!("owner review: {:?}", p.source),
            }
        }
        Lookup::Verified(v, _) if v.as_str() == Some("protected") => TitleProtection::Protected {
            evidence: "owner review".into(),
        },
        _ => TitleProtection::Unknown,
    }
}
