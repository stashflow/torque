//! The only text generator for results. Enforces A7.5:
//! * rendered FPS and displayed FPS are separate; displayed FPS must state
//!   whether it includes generated frames, and generated frames are labeled;
//! * percentage gains are never added — a combined effect is printed only
//!   from a stack that was measured together; [`combine_individual`] exists
//!   so that callers have a path that refuses;
//! * every gain carries its CI; CI crossing zero prints "No measurable gain";
//! * image-quality trade-offs are listed beside the gain;
//! * simulated receipts can never appear in a Rig Report;
//! * every line is screened against `claims_allowed`.

use crate::analysis::{FinalVerdict, GuardOutcome, Receipt};
use crate::design::Metric;
use crate::runner::{FrameScope, ThermalControl};
use std::fmt::Write as _;
use thiserror::Error;
use torque_policy::claims::{screen_copy, Claim, CopyViolation};
use torque_telemetry::recording::Provenance;

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayedFps {
    pub value: f64,
    /// `None` = unknown whether generated frames are included (refused).
    pub includes_generated: Option<bool>,
    pub generator: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Internal or simulator view; simulated data allowed but labeled.
    Internal,
    /// Shareable Rig Report / marketing: real data only.
    RigReport,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report<'a> {
    pub audience: Audience,
    pub receipts: &'a [Receipt],
    /// The combined stack, measured as its own experiment.
    pub stack: Option<&'a Receipt>,
    pub displayed: Option<DisplayedFps>,
    pub image_quality_tradeoffs: Vec<String>,
    pub claims_allowed: Vec<Claim>,
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum ClaimViolation {
    #[error("percentage gains are never added; measure the stack together")]
    SummedGains,
    #[error("simulated results can never appear in a Rig Report")]
    SimulatedInRigReport,
    #[error("displayed FPS must state whether generated frames are included")]
    GeneratedFramesUnknown,
    #[error("frame generation is reported but frame type was not tracked, so rendered FPS cannot be separated")]
    UntrackedWithGeneration,
    #[error("receipt {0} was not finalized with the multiple-comparison correction")]
    NotFinalized(String),
    #[error("copy rejected by the claims screen: {0:?} in {1:?}")]
    Copy(CopyViolation, String),
    #[error("nothing to report")]
    Empty,
}

/// Always refuses: individual results are not additive (A7.4).
pub fn combine_individual(_receipts: &[Receipt]) -> Result<Receipt, ClaimViolation> {
    Err(ClaimViolation::SummedGains)
}

fn metric_name(m: Metric, low_label: &str) -> String {
    match m {
        Metric::AverageFps => "Average rendered FPS".into(),
        Metric::Low1Fps => format!("1% low rendered FPS ({low_label})"),
        Metric::Low01Fps => format!("0.1% low rendered FPS ({low_label})"),
        Metric::FrameTimeVarianceMs2 => "Frame-time variance".into(),
        Metric::DisplayLatencyProxyMs => {
            "Present-to-display latency (proxy, not input-to-photon)".into()
        }
        Metric::EndTemperatureC => "End temperature".into(),
    }
}

fn pct(x: f64, base: f64) -> f64 {
    if base == 0.0 {
        f64::NAN
    } else {
        x / base * 100.0
    }
}

fn receipt_lines(r: &Receipt, label: &str) -> Result<Vec<String>, ClaimViolation> {
    let adj = r
        .holm_adjusted_p
        .ok_or_else(|| ClaimViolation::NotFinalized(r.experiment_id.clone()))?;
    let res = &r.primary.result;
    let name = metric_name(r.primary.metric, &r.low_definition_label);
    let (lo, hi) = (
        pct(res.ci.lower, res.mean_baseline),
        pct(res.ci.upper, res.mean_baseline),
    );
    let mid = pct(res.mean_difference, res.mean_baseline);
    let ci = format!(
        "{:.0}% CI {lo:+.1}% to {hi:+.1}%",
        res.ci.confidence * 100.0
    );
    let mut out = vec![match r.verdict {
        FinalVerdict::Proven => format!(
            "{label}: {name} {mid:+.1}% ({ci}; Holm-adjusted p {adj:.3}; {} blocks)",
            r.blocks
        ),
        FinalVerdict::NoMeasurableGain => format!("{label}: No measurable gain in {name} ({ci})"),
        FinalVerdict::Regression => format!("{label}: Regression in {name} {mid:+.1}% ({ci})"),
        FinalVerdict::NotSignificantAfterCorrection => {
            format!("{label}: No measurable gain after correcting for {} comparisons ({name}, {ci}; adjusted p {adj:.3})", "multiple")
        }
        FinalVerdict::BlockedByGuard => {
            format!("{label}: Not kept: {name} changed {mid:+.1}% ({ci}) but a safeguard failed")
        }
    }];
    for g in &r.guards {
        match g {
            GuardOutcome::Violated {
                metric,
                worsening_percent,
                tolerance_percent,
            } => out.push(format!(
                "  - {} worsened {worsening_percent:.1}% (tolerance {tolerance_percent:.1}%)",
                metric_name(*metric, &r.low_definition_label)
            )),
            GuardOutcome::NotEvaluated { metric } => out.push(format!(
                "  - {} not evaluated (no data)",
                metric_name(*metric, &r.low_definition_label)
            )),
            GuardOutcome::Ok { .. } => {}
        }
    }
    if r.treatment_crashes > 0 {
        out.push(format!(
            "  - {} crash(es) or driver timeouts with the change applied",
            r.treatment_crashes
        ));
    }
    if r.thermal == ThermalControl::NotVerified {
        out.push("  - Thermal state between runs was not verified".into());
    }
    if r.frame_scope == FrameScope::Untracked {
        out.push("  - Frame type not tracked: if frame generation was active, these are not rendered-only figures".into());
    }
    out.push(format!("  - {}", r.generalization));
    Ok(out)
}

pub fn render(rep: &Report<'_>) -> Result<String, ClaimViolation> {
    if rep.receipts.is_empty() {
        return Err(ClaimViolation::Empty);
    }
    let all = rep.receipts.iter().chain(rep.stack);
    let simulated = all.clone().any(|r| r.provenance == Provenance::Simulated);
    if simulated && rep.audience == Audience::RigReport {
        return Err(ClaimViolation::SimulatedInRigReport);
    }
    let mut lines: Vec<String> = Vec::new();
    if simulated {
        lines.push("SIMULATED — not a receipt; never shareable".into());
    }
    for r in rep.receipts {
        lines.extend(receipt_lines(r, &r.feature_id)?);
    }
    match (rep.receipts.len(), rep.stack) {
        (_, Some(s)) => lines.extend(receipt_lines(s, "Combined (measured together)")?),
        (n, None) if n > 1 => {
            lines.push("Combined effect: not measured. Individual results are not additive.".into())
        }
        _ => {}
    }
    if let Some(d) = &rep.displayed {
        match d.includes_generated {
            None => return Err(ClaimViolation::GeneratedFramesUnknown),
            Some(true) => {
                if all.clone().any(|r| r.frame_scope == FrameScope::Untracked) {
                    return Err(ClaimViolation::UntrackedWithGeneration);
                }
                let by = d.generator.as_deref().unwrap_or("frame generation");
                lines.push(format!(
                    "Displayed FPS {:.0} — includes GENERATED frames ({by}); not rendered FPS",
                    d.value
                ));
            }
            Some(false) => lines.push(format!(
                "Displayed FPS {:.0} (no generated frames)",
                d.value
            )),
        }
    }
    for t in &rep.image_quality_tradeoffs {
        lines.push(format!("Image-quality trade-off: {t}"));
    }
    let mut out = String::new();
    for l in lines {
        screen_copy(&l, &rep.claims_allowed).map_err(|v| ClaimViolation::Copy(v, l.clone()))?;
        let _ = writeln!(out, "{l}");
    }
    Ok(out)
}
