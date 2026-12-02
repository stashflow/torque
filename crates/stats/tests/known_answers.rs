#![allow(clippy::unwrap_used, clippy::float_cmp)]

use proptest::prelude::*;
use torque_stats::*;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

#[test]
fn percentile_type7_known_answers() {
    let xs: Vec<f64> = (1..=10).map(f64::from).collect();
    assert!(close(percentile(&xs, 0.0).unwrap(), 1.0));
    assert!(close(percentile(&xs, 50.0).unwrap(), 5.5));
    assert!(close(percentile(&xs, 90.0).unwrap(), 9.1));
    assert!(close(percentile(&xs, 100.0).unwrap(), 10.0));
    assert!(percentile(&xs, 100.5).is_err());
    assert!(percentile(&[], 50.0).is_err());
}

/// 99 frames at 10 ms plus one 50 ms hitch. Hand-computed:
/// total 1040 ms, avg FPS 100000/1040, P99 = 10 + 0.01·40 = 10.4 ms,
/// slowest-1% = one frame of 50 ms, variance = (99·0.4² + 39.6²)/100 = 15.84.
#[test]
fn single_hitch_fixture_shows_why_both_low_definitions_are_labeled() {
    let mut ms = vec![10.0; 99];
    ms.push(50.0);
    let ft = FrameTimes::new(ms).unwrap();
    assert!(close(ft.average_fps(), 100_000.0 / 1040.0));
    assert!(close(ft.frame_time_percentile(99.0).unwrap(), 10.4));
    assert!(close(
        ft.low_fps(1.0, LowDefinition::PercentileFrameTime).unwrap(),
        1000.0 / 10.4
    ));
    assert!(close(
        ft.low_fps(1.0, LowDefinition::MeanOfSlowest).unwrap(),
        20.0
    ));
    assert!(close(
        ft.low_fps(0.1, LowDefinition::MeanOfSlowest).unwrap(),
        20.0
    ));
    assert!(close(ft.frame_time_variance(), 15.84));
    let s = ft.summary(LowDefinition::MeanOfSlowest).unwrap();
    assert_eq!(s.frames, 100);
    assert_eq!(s.low_definition, LowDefinition::MeanOfSlowest);
}

#[test]
fn mean_of_slowest_uses_ceiling_k() {
    // n = 250 -> k(1%) = ceil(2.5) = 3: frames 30, 20, 10 -> 1000·3/60 = 50 FPS.
    let mut ms = vec![5.0; 247];
    ms.extend([10.0, 20.0, 30.0]);
    let ft = FrameTimes::new(ms).unwrap();
    assert!(close(
        ft.low_fps(1.0, LowDefinition::MeanOfSlowest).unwrap(),
        50.0
    ));
}

#[test]
fn invalid_frame_times_are_rejected_not_zeroed() {
    assert!(FrameTimes::new(vec![]).is_err());
    assert!(FrameTimes::new(vec![16.6, 0.0]).is_err());
    assert!(FrameTimes::new(vec![16.6, -1.0]).is_err());
    assert!(FrameTimes::new(vec![16.6, f64::NAN]).is_err());
    assert!(FrameTimes::new(vec![f64::INFINITY]).is_err());
}

#[test]
fn successive_delta_known_answer() {
    let ft = FrameTimes::new(vec![10.0, 12.0, 9.0, 9.0]).unwrap();
    assert!(close(ft.mean_successive_delta().unwrap(), 5.0 / 3.0));
    assert_eq!(
        FrameTimes::new(vec![10.0]).unwrap().mean_successive_delta(),
        None
    );
}

#[test]
fn holm_known_answer() {
    // Sorted 0.005,0.01,0.03,0.04 -> 4·0.005=0.02, 3·0.01=0.03, 2·0.03=0.06, max(0.06, 0.04)=0.06.
    let r = holm_adjust(&[0.01, 0.04, 0.03, 0.005], 0.05).unwrap();
    let expect = [0.03, 0.06, 0.06, 0.02];
    for (a, e) in r.adjusted.iter().zip(expect) {
        assert!(close(*a, e), "{a} vs {e}");
    }
    assert_eq!(r.reject, vec![true, false, false, true]);
    assert!(holm_adjust(&[0.5, 1.5], 0.05).is_err());
    assert!(holm_adjust(&[0.5], 0.0).is_err());
}

#[test]
fn constant_positive_difference_is_an_improvement() {
    let pairs: Vec<(f64, f64)> = (0..8)
        .map(|i| (100.0 + f64::from(i), 105.0 + f64::from(i)))
        .collect();
    let r = paired_analysis(
        &pairs,
        Direction::HigherIsBetter,
        &BootstrapConfig::default(),
    )
    .unwrap();
    assert!(close(r.mean_difference, 5.0));
    assert!(close(r.ci.lower, 5.0) && close(r.ci.upper, 5.0));
    assert_eq!(r.verdict, Verdict::Improvement);
    assert!(r.p_value < 0.001);
    // Same numbers for a lower-is-better metric (e.g. frame time) are a regression.
    let r = paired_analysis(
        &pairs,
        Direction::LowerIsBetter,
        &BootstrapConfig::default(),
    )
    .unwrap();
    assert_eq!(r.verdict, Verdict::Regression);
}

#[test]
fn noisy_zero_effect_is_no_measurable_change() {
    let pairs = [
        (100.0, 101.0),
        (100.0, 99.0),
        (100.0, 101.5),
        (100.0, 98.5),
        (100.0, 100.2),
        (100.0, 99.8),
    ];
    let r = paired_analysis(
        &pairs,
        Direction::HigherIsBetter,
        &BootstrapConfig::default(),
    )
    .unwrap();
    assert_eq!(r.verdict, Verdict::NoMeasurableChange);
    assert!(r.ci.contains_zero());
    assert!(r.p_value > 0.05);
}

#[test]
fn bootstrap_is_deterministic_for_a_seed() {
    let v = [1.0, 2.5, -0.5, 3.0, 0.2, 1.1];
    let cfg = BootstrapConfig::default();
    assert_eq!(
        bootstrap_mean_ci(&v, &cfg).unwrap(),
        bootstrap_mean_ci(&v, &cfg).unwrap()
    );
    let other = BootstrapConfig { seed: 99, ..cfg };
    assert_ne!(
        bootstrap_mean_ci(&v, &cfg).unwrap(),
        bootstrap_mean_ci(&v, &other).unwrap()
    );
}

#[test]
fn bootstrap_rejects_bad_input() {
    let cfg = BootstrapConfig::default();
    assert!(bootstrap_mean_ci(&[1.0], &cfg).is_err());
    assert!(bootstrap_mean_ci(&[1.0, f64::NAN], &cfg).is_err());
    assert!(bootstrap_mean_ci(
        &[1.0, 2.0],
        &BootstrapConfig {
            resamples: 10,
            ..cfg
        }
    )
    .is_err());
    assert!(bootstrap_mean_ci(
        &[1.0, 2.0],
        &BootstrapConfig {
            confidence: 1.0,
            ..cfg
        }
    )
    .is_err());
}

#[test]
fn mad_flags_known_answer() {
    // median 10, MAD 0.1, robust scale 0.14826: 30 -> z ≈ 134.9.
    let flags = mad_flags(&[10.0, 10.1, 9.9, 10.0, 30.0], 3.5).unwrap();
    assert_eq!(flags, vec![false, false, false, false, true]);
    assert_eq!(
        mad_flags(&[5.0, 5.0, 5.0, 9.0], 3.5).unwrap(),
        vec![false; 4]
    );
}

/// Empirical coverage of the 95% percentile bootstrap for the mean of n = 20
/// Gaussian samples. Expected near 0.95; percentile bootstrap under-covers a
/// little at small n, so the accepted band is wide but would catch a broken CI.
#[test]
fn bootstrap_coverage_is_plausible() {
    let mut rng = SplitMix64::new(42);
    let mut uniform = move || (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    let trials = 300;
    let mut covered = 0;
    for t in 0..trials {
        let sample: Vec<f64> = (0..20)
            .map(|_| {
                let (u1, u2) = (uniform().max(f64::MIN_POSITIVE), uniform());
                3.0 + 2.0 * (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
            })
            .collect();
        let cfg = BootstrapConfig {
            resamples: 1000,
            confidence: 0.95,
            seed: t,
        };
        let ci = bootstrap_mean_ci(&sample, &cfg).unwrap();
        if ci.lower <= 3.0 && 3.0 <= ci.upper {
            covered += 1;
        }
    }
    let coverage = f64::from(covered) / f64::from(trials as u32);
    assert!((0.88..=0.99).contains(&coverage), "coverage {coverage}");
}

fn frame_vec() -> impl Strategy<Value = Vec<f64>> {
    proptest::collection::vec(0.5f64..200.0, 1..2000)
}

proptest! {
    #[test]
    fn percentile_is_bounded_and_monotone(xs in frame_vec(), p in 0.0f64..100.0, q in 0.0f64..100.0) {
        let ft = FrameTimes::new(xs.clone()).unwrap();
        let (lo, hi) = (p.min(q), p.max(q));
        let a = ft.frame_time_percentile(lo).unwrap();
        let b = ft.frame_time_percentile(hi).unwrap();
        let min = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let max = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        prop_assert!(a <= b + 1e-12);
        prop_assert!(a >= min - 1e-12 && b <= max + 1e-12);
    }

    #[test]
    fn mean_of_slowest_lows_never_exceed_average(xs in frame_vec()) {
        let ft = FrameTimes::new(xs).unwrap();
        let avg = ft.average_fps();
        let l1 = ft.low_fps(1.0, LowDefinition::MeanOfSlowest).unwrap();
        let l01 = ft.low_fps(0.1, LowDefinition::MeanOfSlowest).unwrap();
        prop_assert!(l1 <= avg * (1.0 + 1e-12));
        prop_assert!(l01 <= l1 * (1.0 + 1e-12));
    }

    #[test]
    fn holm_adjusted_bounds(ps in proptest::collection::vec(0.0f64..=1.0, 1..30)) {
        let r = holm_adjust(&ps, 0.05).unwrap();
        for (raw, adj) in ps.iter().zip(&r.adjusted) {
            prop_assert!(*adj >= *raw - 1e-15 && *adj <= 1.0);
        }
        // Adjusted p-values preserve the ordering of raw p-values.
        for i in 0..ps.len() {
            for j in 0..ps.len() {
                if ps[i] < ps[j] {
                    prop_assert!(r.adjusted[i] <= r.adjusted[j]);
                }
            }
        }
    }

    #[test]
    fn ci_is_ordered_and_finite(v in proptest::collection::vec(-1e3f64..1e3, 2..50), seed in any::<u64>()) {
        let cfg = BootstrapConfig { resamples: 200, confidence: 0.9, seed };
        let ci = bootstrap_mean_ci(&v, &cfg).unwrap();
        prop_assert!(ci.lower.is_finite() && ci.upper.is_finite() && ci.lower <= ci.upper);
    }
}

#[test]
fn splitmix64_matches_published_first_output_and_cpp_bench_model() {
    // Same constant is asserted in native/bench/tests/scene_spec_tests.cpp.
    assert_eq!(SplitMix64::new(0).next_u64(), 0xE220_A839_7B1D_CDAF);
}

#[test]
fn unpaired_bootstrap_known_cases() {
    let cfg = BootstrapConfig::default();
    let a = [100.0, 101.0, 99.0, 100.5, 99.5];
    let b = [90.0, 91.0, 89.0, 90.5, 89.5];
    let ci = bootstrap_diff_ci(&a, &b, &cfg).unwrap();
    assert!(ci.upper < 0.0 && ci.lower > -12.0, "{ci:?}");
    let same = bootstrap_diff_ci(&a, &a, &cfg).unwrap();
    assert!(same.contains_zero());
    assert!(bootstrap_diff_ci(&a, &[1.0], &cfg).is_err());
}
