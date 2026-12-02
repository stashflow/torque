use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ScaleError {
    #[error("output size must be non-zero and at most 16384 per side")]
    Output,
    #[error("scale ratio must be finite and within [1.0, 4.0]")]
    Ratio,
}

/// Output size divided by `ratio` (output/render, ≥ 1), rounded to the
/// nearest even number (chroma-subsampled capture formats need even sizes),
/// never below 2.
pub fn render_size(out_w: u32, out_h: u32, ratio: f64) -> Result<(u32, u32), ScaleError> {
    if out_w == 0 || out_h == 0 || out_w > 16384 || out_h > 16384 {
        return Err(ScaleError::Output);
    }
    if !ratio.is_finite() || !(1.0..=4.0).contains(&ratio) {
        return Err(ScaleError::Ratio);
    }
    let f = |v: u32| -> u32 {
        let x = (f64::from(v) / ratio / 2.0).round() * 2.0;
        // Bounded: v ≤ 16384 and ratio ≥ 1, so x ≤ 16384.
        (x as u32).clamp(2, v.max(2))
    };
    Ok((f(out_w), f(out_h)))
}

/// Share of output pixels actually rendered (0, 1].
pub fn pixel_fraction(out: (u32, u32), render: (u32, u32)) -> f64 {
    (f64::from(render.0) * f64::from(render.1)) / (f64::from(out.0) * f64::from(out.1))
}
