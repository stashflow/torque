//! CPU reference upscalers over single-channel f32 images, row-major,
//! pixel centers at (i + 0.5). Edge handling: clamp.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ImageError {
    #[error("image dimensions do not match pixel count, or a side is zero or above 16384")]
    Shape,
}

impl Image {
    pub fn new(w: usize, h: usize, px: Vec<f32>) -> Result<Self, ImageError> {
        if w == 0 || h == 0 || w > 16384 || h > 16384 || w.checked_mul(h) != Some(px.len()) {
            return Err(ImageError::Shape);
        }
        Ok(Self { w, h, px })
    }

    fn at(&self, x: isize, y: isize) -> f32 {
        let xi = x.clamp(0, self.w as isize - 1) as usize;
        let yi = y.clamp(0, self.h as isize - 1) as usize;
        self.px[yi * self.w + xi]
    }
}

fn check_dims(w: usize, h: usize) -> Result<(), ImageError> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(ImageError::Shape);
    }
    Ok(())
}

fn src_coord(dst_i: usize, dst_n: usize, src_n: usize) -> f64 {
    (dst_i as f64 + 0.5) * src_n as f64 / dst_n as f64 - 0.5
}

pub fn bilinear(src: &Image, w: usize, h: usize) -> Result<Image, ImageError> {
    check_dims(w, h)?;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let sy = src_coord(y, h, src.h);
        let y0 = sy.floor();
        let fy = (sy - y0) as f32;
        for x in 0..w {
            let sx = src_coord(x, w, src.w);
            let x0 = sx.floor();
            let fx = (sx - x0) as f32;
            let (xi, yi) = (x0 as isize, y0 as isize);
            let top = src.at(xi, yi) * (1.0 - fx) + src.at(xi + 1, yi) * fx;
            let bot = src.at(xi, yi + 1) * (1.0 - fx) + src.at(xi + 1, yi + 1) * fx;
            px.push(top * (1.0 - fy) + bot * fy);
        }
    }
    Image::new(w, h, px)
}

fn lanczos2(x: f64) -> f64 {
    let x = x.abs();
    if x < 1e-12 {
        1.0
    } else if x >= 2.0 {
        0.0
    } else {
        let px = std::f64::consts::PI * x;
        2.0 * px.sin() * (px / 2.0).sin() / (px * px)
    }
}

/// Separable Lanczos-2 with normalized weights; output clamped to the
/// local 4×4 min/max to suppress ringing (the usual anti-ringing step).
pub fn lanczos2_upscale(src: &Image, w: usize, h: usize) -> Result<Image, ImageError> {
    check_dims(w, h)?;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let sy = src_coord(y, h, src.h);
        let y0 = sy.floor() as isize;
        for x in 0..w {
            let sx = src_coord(x, w, src.w);
            let x0 = sx.floor() as isize;
            let (mut acc, mut wsum) = (0.0f64, 0.0f64);
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for j in -1..=2 {
                let wy = lanczos2(sy - (y0 + j) as f64);
                for i in -1..=2 {
                    let wx = lanczos2(sx - (x0 + i) as f64);
                    let v = src.at(x0 + i, y0 + j);
                    acc += f64::from(v) * wx * wy;
                    wsum += wx * wy;
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            let v = if wsum.abs() > 1e-12 {
                (acc / wsum) as f32
            } else {
                src.at(x0, y0)
            };
            px.push(v.clamp(lo, hi));
        }
    }
    Image::new(w, h, px)
}
