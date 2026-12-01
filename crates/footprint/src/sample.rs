use crate::Sample;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SampleError {
    #[error("reading {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("unexpected format in {0}")]
    Format(String),
    #[error("process sampling is not implemented on this platform (see U-FP-1)")]
    Unsupported,
}

#[cfg(target_os = "linux")]
fn read(path: String) -> Result<String, SampleError> {
    std::fs::read_to_string(&path).map_err(|source| SampleError::Io { path, source })
}

#[cfg(target_os = "linux")]
fn field(text: &str, key: &str, path: &str) -> Result<u64, SampleError> {
    text.lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|rest| rest.trim_start_matches(':').split_whitespace().next())
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| SampleError::Format(format!("{path}: {key}")))
}

/// Reads cumulative counters for `pid`. `at_ms` is supplied by the caller's
/// monotonic clock.
#[cfg(target_os = "linux")]
pub fn sample_process(pid: u32, at_ms: u64) -> Result<Sample, SampleError> {
    let sched_path = format!("/proc/{pid}/schedstat");
    let cpu_time_ns = read(sched_path.clone())?
        .split_whitespace()
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or(SampleError::Format(sched_path))?;
    let status_path = format!("/proc/{pid}/status");
    let status = read(status_path.clone())?;
    let rss_kib = field(&status, "VmRSS", &status_path)?;
    let vol = field(&status, "voluntary_ctxt_switches", &status_path)?;
    let invol = field(&status, "nonvoluntary_ctxt_switches", &status_path)?;
    let io_path = format!("/proc/{pid}/io");
    let io = read(io_path.clone())?;
    Ok(Sample {
        at_ms,
        cpu_time_ns,
        rss_bytes: rss_kib.saturating_mul(1024),
        io_read_bytes: field(&io, "read_bytes", &io_path)?,
        io_write_bytes: field(&io, "write_bytes", &io_path)?,
        context_switches: vol.saturating_add(invol),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn sample_process(_pid: u32, _at_ms: u64) -> Result<Sample, SampleError> {
    Err(SampleError::Unsupported)
}
