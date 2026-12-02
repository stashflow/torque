//! P6 golden tests: render scale, frame-generation pacing, reference upscalers.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp)]

use torque_overlay::pacing::{describe, schedule, PacingError};
use torque_overlay::scale::{pixel_fraction, render_size, ScaleError};
use torque_overlay::upscale::{bilinear, lanczos2_upscale, Image};
use torque_policy::claims::{screen_copy, Claim};

#[test]
fn render_scale_goldens() {
    assert_eq!(render_size(3840, 2160, 1.5).unwrap(), (2560, 1440));
    assert_eq!(render_size(3840, 2160, 2.0).unwrap(), (1920, 1080));
    assert_eq!(render_size(3840, 2160, 1.7).unwrap(), (2258, 1270));
    assert_eq!(render_size(1920, 1080, 1.0).unwrap(), (1920, 1080));
    assert_eq!(render_size(3, 3, 4.0).unwrap(), (2, 2));
    assert_eq!(render_size(0, 1080, 1.5), Err(ScaleError::Output));
    for r in [0.5, 4.5, f64::NAN, f64::INFINITY] {
        assert_eq!(render_size(1920, 1080, r), Err(ScaleError::Ratio));
    }
    assert!((pixel_fraction((3840, 2160), (1920, 1080)) - 0.25).abs() < 1e-12);
}

#[test]
fn frame_generation_keeps_rendered_and_displayed_separate() {
    let t: Vec<f64> = (0..61).map(|i| f64::from(i) * 1000.0 / 60.0).collect();
    let (shown, r) = schedule(&t, 2).unwrap();
    assert!((r.rendered_fps - 60.0).abs() < 1e-9);
    assert!((r.displayed_fps - 120.0).abs() < 1e-9);
    assert!((r.generated_share - 0.5).abs() < 1e-12);
    assert!((r.added_latency_model_lower_bound_ms - 1000.0 / 60.0).abs() < 1e-9);
    assert_eq!(shown.len(), 120);
    assert!(shown.windows(2).all(|w| w[1].at_ms > w[0].at_ms));
    // No rendered frame is shown before it exists plus one interval.
    assert!(shown
        .iter()
        .filter(|s| s.rendered)
        .zip(&t[1..])
        .all(|(s, &b)| s.at_ms >= b));
    // Multiplier 1 = no generation, still one interval of hold in this model.
    let (_, r1) = schedule(&t, 1).unwrap();
    assert_eq!(r1.generated_share, 0.0);
    assert!(matches!(schedule(&t, 5), Err(PacingError::Multiplier)));
    assert!(matches!(schedule(&[1.0], 2), Err(PacingError::TooFew)));
    assert!(matches!(schedule(&[1.0, 1.0], 2), Err(PacingError::Order)));
    assert!(matches!(
        schedule(&[1.0, f64::NAN], 2),
        Err(PacingError::Order)
    ));
}

#[test]
fn frame_generation_copy_passes_the_claims_screen() {
    let t: Vec<f64> = (0..31).map(|i| f64::from(i) * 1000.0 / 30.0).collect();
    let (_, r) = schedule(&t, 3).unwrap();
    let text = describe(&r);
    assert!(text.contains("generated"));
    screen_copy(
        &text,
        &[
            Claim::RenderedFpsMeasured,
            Claim::DisplayedFpsGeneratedLabeled,
        ],
    )
    .unwrap();
}

#[test]
fn bilinear_golden_2x2_to_4x4() {
    let src = Image::new(2, 2, vec![0.0, 1.0, 2.0, 3.0]).unwrap();
    let out = bilinear(&src, 4, 4).unwrap();
    let want = [
        0.0, 0.25, 0.75, 1.0, //
        0.5, 0.75, 1.25, 1.5, //
        1.5, 1.75, 2.25, 2.5, //
        2.0, 2.25, 2.75, 3.0,
    ];
    for (g, w) in out.px.iter().zip(want) {
        assert!((g - w).abs() < 1e-6, "{:?}", out.px);
    }
}

#[test]
fn upscalers_preserve_constants_and_identity_and_lanczos_does_not_ring() {
    let flat = Image::new(5, 3, vec![0.4; 15]).unwrap();
    for f in [bilinear, lanczos2_upscale] {
        let o = f(&flat, 13, 7).unwrap();
        assert!(o.px.iter().all(|v| (v - 0.4).abs() < 1e-6));
    }
    let ramp = Image::new(4, 4, (0..16).map(|i| i as f32 / 15.0).collect()).unwrap();
    for f in [bilinear, lanczos2_upscale] {
        let o = f(&ramp, 4, 4).unwrap();
        for (a, b) in o.px.iter().zip(&ramp.px) {
            assert!((a - b).abs() < 1e-5);
        }
    }
    // Hard step edge: output stays inside [0, 1].
    let step = Image::new(8, 1, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]).unwrap();
    let o = lanczos2_upscale(&step, 24, 1).unwrap();
    assert!(o.px.iter().all(|v| (0.0..=1.0).contains(v)));
    assert!(Image::new(2, 2, vec![0.0; 3]).is_err());
    assert!(bilinear(&step, 0, 4).is_err());
}
