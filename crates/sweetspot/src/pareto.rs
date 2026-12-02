//! Per-setting cost, bottleneck-aware pruning and Pareto selection.
//! Gains come only from A/B Proof receipts; a candidate without a receipt or
//! without an image-quality score is never recommended.

use crate::adapters::{CostDomain, SettingDef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use torque_proof::analysis::{FinalVerdict, Receipt};
use torque_radar::Bottleneck;

/// Gain of the primary metric relative to baseline, percent, with its CI.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Gain {
    pub mean_pct: f64,
    pub lower_pct: f64,
    pub upper_pct: f64,
    pub proven: bool,
}

pub fn gain_from_receipt(r: &Receipt) -> Option<Gain> {
    let res = &r.primary.result;
    if res.mean_baseline == 0.0 {
        return None;
    }
    let p = |x: f64| x / res.mean_baseline * 100.0;
    Some(Gain {
        mean_pct: p(res.mean_difference),
        lower_pct: p(res.ci.lower),
        upper_pct: p(res.ci.upper),
        proven: r.verdict == FinalVerdict::Proven,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub levels: BTreeMap<String, String>,
    pub gain: Option<Gain>,
    /// 1 − SSIM against the user's current settings; `None` = not measured.
    pub perceptual_loss: Option<f64>,
}

/// Which settings are worth testing for a bottleneck: relieving the
/// non-limiting processor cannot raise throughput.
pub fn prune_for_bottleneck(defs: &[SettingDef], b: Bottleneck) -> Vec<&SettingDef> {
    let keep = |d: CostDomain| match b {
        Bottleneck::GpuBound => matches!(d, CostDomain::Gpu | CostDomain::Vram | CostDomain::Mixed),
        Bottleneck::VramBound => matches!(d, CostDomain::Vram | CostDomain::Mixed),
        Bottleneck::CpuBound => matches!(d, CostDomain::Cpu | CostDomain::Mixed),
        // A cap or sync limits the rate: no setting can add throughput.
        Bottleneck::FrameLimited => false,
        Bottleneck::PacingBound | Bottleneck::Undetermined => true,
    };
    defs.iter().filter(|d| keep(d.cost_domain)).collect()
}

/// Proven candidates not dominated on (conservative gain = CI lower bound ↑,
/// perceptual loss ↓). Unproven or unmeasured candidates are excluded: an
/// unproven result must not knock a proven one off the front.
pub fn pareto_front(cands: &[Candidate]) -> Vec<&Candidate> {
    let measured: Vec<(&Candidate, f64, f64)> = cands
        .iter()
        .filter(|c| c.gain.is_some_and(|g| g.proven))
        .filter_map(|c| Some((c, c.gain?.lower_pct, c.perceptual_loss?)))
        .filter(|(_, g, l)| g.is_finite() && l.is_finite())
        .collect();
    measured
        .iter()
        .filter(|(_, g, l)| {
            !measured
                .iter()
                .any(|(_, g2, l2)| g2 >= g && l2 <= l && (g2 > g || l2 < l))
        })
        .map(|(c, _, _)| *c)
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recommendation<'a> {
    pub pick: Option<&'a Candidate>,
    pub excluded: Vec<(String, &'static str)>,
}

/// Best proven candidate on the front within the user's quality budget;
/// `pick: None` is an honest "keep your current settings".
pub fn recommend(cands: &[Candidate], max_loss: f64) -> Recommendation<'_> {
    let mut excluded = Vec::new();
    for c in cands {
        let why = match (c.gain, c.perceptual_loss) {
            (None, _) => Some("no A/B receipt"),
            (_, None) => Some("image quality not measured"),
            (Some(g), _) if !g.proven => Some("gain not proven"),
            (_, Some(l)) if l > max_loss => Some("exceeds image-quality budget"),
            _ => None,
        };
        if let Some(w) = why {
            excluded.push((c.id.clone(), w));
        }
    }
    let pick = pareto_front(cands)
        .into_iter()
        .filter(|c| {
            c.gain.is_some_and(|g| g.proven) && c.perceptual_loss.is_some_and(|l| l <= max_loss)
        })
        .max_by(|a, b| {
            let (ga, gb) = (
                a.gain.map_or(f64::MIN, |g| g.lower_pct),
                b.gain.map_or(f64::MIN, |g| g.lower_pct),
            );
            ga.total_cmp(&gb).then_with(|| b.id.cmp(&a.id))
        });
    Recommendation { pick, excluded }
}
