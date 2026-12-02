//! Image-quality indicator (A7.6): SSIM (Wang, Bovik, Sheikh, Simoncelli,
//! IEEE TIP 2004) on luma, reimplemented from the published formula.
//! Windows are 8×8 with stride 4 (a common simplification of the 11×11
//! Gaussian window); constants C1 = (0.01·L)², C2 = (0.03·L)², L = 255.
//! Reported as loss = 1 − mean SSIM. An indicator, not a verdict.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct LumaImage {
    pub width: usize,
    pub height: usize,
    /// Row-major luma in [0, 255].
    pub pixels: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QualityError {
    #[error("images differ in size")]
    SizeMismatch,
    #[error("image smaller than one 8x8 window or pixel buffer size wrong")]
    BadImage,
    #[error("pixel values must be finite and within [0, 255]")]
    BadPixel,
}

impl LumaImage {
    pub fn new(width: usize, height: usize, pixels: Vec<f64>) -> Result<Self, QualityError> {
        if width < 8 || height < 8 || pixels.len() != width * height {
            return Err(QualityError::BadImage);
        }
        if pixels
            .iter()
            .any(|p| !p.is_finite() || !(0.0..=255.0).contains(p))
        {
            return Err(QualityError::BadPixel);
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
}

const WIN: usize = 8;
const STRIDE: usize = 4;

pub fn ssim(a: &LumaImage, b: &LumaImage) -> Result<f64, QualityError> {
    if (a.width, a.height) != (b.width, b.height) {
        return Err(QualityError::SizeMismatch);
    }
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let n = (WIN * WIN) as f64;
    let mut total = 0.0;
    let mut count = 0usize;
    let mut y = 0;
    while y + WIN <= a.height {
        let mut x = 0;
        while x + WIN <= a.width {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for dy in 0..WIN {
                for dx in 0..WIN {
                    let i = (y + dy) * a.width + x + dx;
                    let (p, q) = (a.pixels[i], b.pixels[i]);
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let (ma, mb) = (sa / n, sb / n);
            let va = (saa / n - ma * ma).max(0.0);
            let vb = (sbb / n - mb * mb).max(0.0);
            let cov = sab / n - ma * mb;
            total += ((2.0 * ma * mb + c1) * (2.0 * cov + c2))
                / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            count += 1;
            x += STRIDE;
        }
        y += STRIDE;
    }
    Ok(total / count as f64)
}

pub fn perceptual_loss(reference: &LumaImage, test: &LumaImage) -> Result<f64, QualityError> {
    Ok((1.0 - ssim(reference, test)?).max(0.0))
}
