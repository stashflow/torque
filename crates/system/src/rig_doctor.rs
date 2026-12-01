//! Rig Doctor (A3): read-only audit first, then a small set of reversible
//! fixes. Detection is a rule pack (`features/rig-doctor/rules.json`); this
//! module supplies the facts and maps the few fixable findings to change
//! requests. BIOS-level findings (XMP/EXPO, memory channels, ReBAR) are
//! guidance only and have no fix here, by design.

use crate::catalog::{scheme_name, SCHEME_BALANCED};
use crate::platform::{DisplayMode, Platform};
use torque_actuator::{ChangeRequest, Target};
use torque_rules::{evaluate_pack, CompiledPack, FactValue, Facts, Limits, RuleOutcome};

/// Facts that do not come from `Platform` (other probes or the owner).
/// `None` means unknown and is published as `Unknown`, never as 0.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExternalFacts {
    pub on_ac_power: Option<bool>,
    pub memory_channels: Option<u32>,
    pub memory_configured_mts: Option<u32>,
    pub memory_rated_mts: Option<u32>,
}

fn num(v: Option<f64>) -> FactValue {
    v.filter(|x| x.is_finite())
        .map_or(FactValue::Unknown, FactValue::Number)
}

fn best_refresh(modes: &[DisplayMode], cur: &DisplayMode) -> Option<DisplayMode> {
    modes
        .iter()
        .filter(|m| {
            (m.width, m.height, m.bits_per_pixel) == (cur.width, cur.height, cur.bits_per_pixel)
        })
        .max_by_key(|m| m.refresh_hz)
        .copied()
}

/// Collects Rig Doctor facts. Platform errors become `Unknown` facts.
pub fn collect_facts(p: &dyn Platform, display: &str, ext: &ExternalFacts) -> Facts {
    let mut f = Facts::new();
    let scheme = p.power_active_scheme().ok();
    f.insert(
        "power.scheme".into(),
        scheme.as_deref().map_or(FactValue::Unknown, |g| {
            FactValue::Text(scheme_name(g).into())
        }),
    );
    f.insert(
        "power.on_ac".into(),
        ext.on_ac_power.map_or(FactValue::Unknown, FactValue::Bool),
    );
    let cur = p.display_current(display).ok();
    let best = match (&cur, p.display_modes(display).ok()) {
        (Some(c), Some(m)) => best_refresh(&m, c),
        _ => None,
    };
    f.insert(
        "display.refresh_hz".into(),
        num(cur.map(|c| f64::from(c.refresh_hz))),
    );
    f.insert(
        "display.max_refresh_hz_at_resolution".into(),
        num(best.map(|b| f64::from(b.refresh_hz))),
    );
    f.insert(
        "memory.channels".into(),
        num(ext.memory_channels.map(f64::from)),
    );
    f.insert(
        "memory.configured_mts".into(),
        num(ext.memory_configured_mts.map(f64::from)),
    );
    f.insert(
        "memory.rated_mts".into(),
        num(ext.memory_rated_mts.map(f64::from)),
    );
    f
}

#[derive(Debug, Clone, PartialEq)]
pub struct RigReport {
    pub fired: Vec<String>,
    /// Rules that could not be decided, with the unknown facts.
    pub undetermined: Vec<(String, Vec<String>)>,
    pub errors: Vec<String>,
    pub checks_run: usize,
}

impl RigReport {
    /// "Already healthy" (A3): nothing fired and nothing errored. Undetermined
    /// checks are reported alongside, never counted as healthy or unhealthy.
    pub fn healthy(&self) -> bool {
        self.fired.is_empty() && self.errors.is_empty()
    }
}

pub fn audit(pack: &CompiledPack, facts: &Facts) -> RigReport {
    let mut r = RigReport {
        fired: vec![],
        undetermined: vec![],
        errors: vec![],
        checks_run: pack.pack.rules.len(),
    };
    for o in evaluate_pack(pack, facts, &Limits::default()) {
        match o {
            RuleOutcome::Fired { rule_id } => r.fired.push(rule_id),
            RuleOutcome::NotFired { .. } => {}
            RuleOutcome::Undetermined {
                rule_id,
                unknown_facts,
            } => r.undetermined.push((rule_id, unknown_facts)),
            RuleOutcome::Error { rule_id, error } => r.errors.push(format!("{rule_id}: {error}")),
        }
    }
    r
}

/// Fix proposals for fired findings that have a reversible OS-level fix.
/// Each is applied only through the journaled engine (and Clean Lane fixes
/// are A/B-tested by A/B Proof before being kept).
pub fn plan_fixes(report: &RigReport, p: &dyn Platform, display: &str) -> Vec<ChangeRequest> {
    let mut out = Vec::new();
    for id in &report.fired {
        match id.as_str() {
            "rig.display.refresh_below_max" => {
                if let (Ok(cur), Ok(modes)) = (p.display_current(display), p.display_modes(display))
                {
                    if let Some(best) =
                        best_refresh(&modes, &cur).filter(|b| b.refresh_hz > cur.refresh_hz)
                    {
                        out.push(ChangeRequest {
                            actuator_id: crate::actuators::DisplayRefreshActuator::ID.into(),
                            target: Target(display.into()),
                            intended: crate::actuators::DisplayRefreshActuator::state(&best),
                            why_key: "ledger.rig.refresh_to_max".into(),
                        });
                    }
                }
            }
            "rig.power.saver_on_ac" => out.push(ChangeRequest {
                actuator_id: crate::actuators::PowerPlanActuator::ID.into(),
                target: Target("active".into()),
                intended: crate::actuators::PowerPlanActuator::state(SCHEME_BALANCED),
                why_key: "ledger.rig.power_saver_on_ac".into(),
            }),
            _ => {}
        }
    }
    out
}
