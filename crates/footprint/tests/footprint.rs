#![allow(clippy::unwrap_used, clippy::float_cmp)]

use torque_footprint::*;

fn s(at_ms: u64, cpu_ms: u64, rss: u64, io: u64, cs: u64) -> Sample {
    Sample {
        at_ms,
        cpu_time_ns: cpu_ms * 1_000_000,
        rss_bytes: rss,
        io_read_bytes: io,
        io_write_bytes: 0,
        context_switches: cs,
    }
}

#[test]
fn summary_known_answer() {
    // 60 s window, 600 ms CPU -> 1% of a core; 6 MB I/O -> 6 MB/min; 120 switches -> 120/min.
    let u = summarize(&[
        s(0, 0, 10, 0, 0),
        s(30_000, 300, 30, 1_000_000, 60),
        s(60_000, 600, 20, 6_000_000, 120),
    ])
    .unwrap();
    assert_eq!(u.wall_ms, 60_000);
    assert!((u.cpu_percent_of_core - 1.0).abs() < 1e-12);
    assert_eq!(u.peak_rss_bytes, 30);
    assert!((u.io_bytes_per_min - 6_000_000.0).abs() < 1e-6);
    assert!((u.wakeups_per_min - 120.0).abs() < 1e-9);
}

#[test]
fn bad_windows_are_errors() {
    assert_eq!(
        summarize(&[s(0, 0, 0, 0, 0)]),
        Err(UsageError::TooFewSamples)
    );
    assert_eq!(
        summarize(&[s(5, 0, 0, 0, 0), s(5, 1, 0, 0, 0)]),
        Err(UsageError::EmptyWindow)
    );
    assert_eq!(
        summarize(&[s(0, 5, 0, 0, 0), s(10, 4, 0, 0, 0)]),
        Err(UsageError::NonMonotonic(1))
    );
}

#[test]
fn unset_budgets_never_pass() {
    let u = summarize(&[s(0, 0, 1, 0, 0), s(1000, 1, 1, 0, 0)]).unwrap();
    let unset = Budget {
        name: "service-idle".into(),
        provenance: "unset until pilot".into(),
        cpu_percent_of_core: Limit::Unset,
        peak_rss_bytes: Limit::Unset,
        io_bytes_per_min: Limit::Unset,
        wakeups_per_min: Limit::Unset,
    };
    let v = evaluate(&u, &unset);
    assert!(v.iter().all(|m| m.verdict == Verdict::NoBudget));
    assert!(!passes(&v));
    let set = Budget {
        cpu_percent_of_core: Limit::Max(0.05),
        peak_rss_bytes: Limit::Max(10.0),
        io_bytes_per_min: Limit::Max(0.0),
        wakeups_per_min: Limit::Max(0.0),
        ..unset
    };
    let v = evaluate(&u, &set);
    assert_eq!(v[0].verdict, Verdict::Over); // 0.1% > 0.05%
    assert_eq!(v[1].verdict, Verdict::Within);
    assert!(!passes(&v));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_sampler_reads_this_process() {
    let pid = std::process::id();
    let a = sample_process(pid, 0).unwrap();
    let t = std::time::Instant::now();
    let mut x = 0u64;
    while t.elapsed().as_millis() < 50 {
        x = x.wrapping_add(std::hint::black_box(1));
    }
    let b = sample_process(pid, 50).unwrap();
    assert!(x > 0);
    assert!(b.cpu_time_ns > a.cpu_time_ns, "{a:?} {b:?}");
    assert!(b.rss_bytes > 0);
    assert!(summarize(&[a, b]).unwrap().cpu_percent_of_core > 0.0);
}
