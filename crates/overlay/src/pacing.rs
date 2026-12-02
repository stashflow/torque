use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PacingError {
    #[error("need at least two rendered frames")]
    TooFew,
    #[error("timestamps must be finite and strictly increasing")]
    Order,
    #[error("multiplier must be 1..=4")]
    Multiplier,
}

/// One displayed frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Shown {
    pub at_ms: f64,
    /// false = generated (interpolated) frame.
    pub rendered: bool,
}

/// Honest summary. There is deliberately no "fps gain" field.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PacingReport {
    pub rendered_fps: f64,
    pub displayed_fps: f64,
    pub generated_share: f64,
    /// Interpolation must hold rendered frame N until N+1 exists, so each
    /// rendered frame is shown at least one rendered interval late. This is
    /// a model lower bound, not a measurement.
    pub added_latency_model_lower_bound_ms: f64,
}

/// Interpolating frame generation: between rendered frames N and N+1,
/// `multiplier - 1` generated frames are shown at equal spacing; the whole
/// sequence is delayed by one rendered interval (frame N is shown when N+1
/// arrives). Input: rendered present times in ms.
pub fn schedule(
    rendered_ms: &[f64],
    multiplier: u32,
) -> Result<(Vec<Shown>, PacingReport), PacingError> {
    if !(1..=4).contains(&multiplier) {
        return Err(PacingError::Multiplier);
    }
    if rendered_ms.len() < 2 {
        return Err(PacingError::TooFew);
    }
    if rendered_ms.iter().any(|t| !t.is_finite()) || rendered_ms.windows(2).any(|w| w[1] <= w[0]) {
        return Err(PacingError::Order);
    }
    let mut out = Vec::with_capacity(rendered_ms.len() * multiplier as usize);
    let mut delay_sum = 0.0;
    for w in rendered_ms.windows(2) {
        let (a, b) = (w[0], w[1]);
        let iv = b - a;
        delay_sum += iv;
        // Frame N displayed when N+1 is available; generated frames follow
        // within the next interval.
        out.push(Shown {
            at_ms: b,
            rendered: true,
        });
        for k in 1..multiplier {
            out.push(Shown {
                at_ms: b + iv * f64::from(k) / f64::from(multiplier),
                rendered: false,
            });
        }
    }
    let n_int = (rendered_ms.len() - 1) as f64;
    let span = rendered_ms[rendered_ms.len() - 1] - rendered_ms[0];
    let generated = out.iter().filter(|s| !s.rendered).count() as f64;
    let report = PacingReport {
        rendered_fps: n_int * 1000.0 / span,
        displayed_fps: n_int * f64::from(multiplier) * 1000.0 / span,
        generated_share: generated / out.len() as f64,
        added_latency_model_lower_bound_ms: delay_sum / n_int,
    };
    Ok((out, report))
}

/// Copy for a user-facing line. Generated frames are never described as
/// performance; the policy claims screen (torque-policy) applies on top.
pub fn describe(r: &PacingReport) -> String {
    format!(
        "Rendered {:.1} FPS; displayed {:.1} frames/s of which {:.0}% are generated. Generated frames add smoothness, not responsiveness, and add at least {:.1} ms of latency (model).",
        r.rendered_fps,
        r.displayed_fps,
        r.generated_share * 100.0,
        r.added_latency_model_lower_bound_ms
    )
}
