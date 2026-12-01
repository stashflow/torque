//! PresentMon console-application integration.
//!
//! Verified against PresentMon 2.6.1 (`Version.props`), commit
//! e580ac87f21ce7885df7bce46d5022ad789a2eac, files `PresentMon/CsvOutput.cpp`
//! (header and row writers) and `PresentMon/CommandLine.cpp` (argument
//! names). Facts this module depends on:
//! * Default-mode header: base columns, then the "TimeIn*/MsBetweenPresents"
//!   block, then "CPUStartTime*/MsBetweenAppStart/MsCPUBusy/MsCPUWait/MsGPU*".
//! * "NA" marks not-displayed/absent display metrics.
//! * MsBetweenAppStart, MsCPUBusy and MsCPUWait are written as 0 when the
//!   metric is missing (`WriteMetricOrZero`), so 0 there means unknown.
//! * GPU metrics are printed raw; a missing one is NaN, which MSVC prints as
//!   text such as "nan" or "-nan(ind)".
//! * FrameType strings: "Application", "Intel XeSS-FG", "AMD AFMF",
//!   "AMD FSR-FG", "Unknown" (only with --track_frame_type).
//!
//! Only the default metric mode is supported; `--v1_metrics` and
//! `--v2_metrics` layouts are rejected, and the runner never requests them.

use crate::frame::{FrameOrigin, FrameRecord};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use thiserror::Error;

pub const VERIFIED_PRESENTMON_VERSION: &str = "2.6.1";
const MAX_LINE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HeaderError {
    #[error("empty input: no header line")]
    Empty,
    #[error("missing required column {0}")]
    MissingColumn(&'static str),
    #[error("duplicate column {0}")]
    DuplicateColumn(String),
    #[error("unsupported column layout: {0}")]
    Unsupported(String),
    #[error("I/O reading header: {0}")]
    Io(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RowError {
    #[error("line {line}: expected {expected} fields, found {found}")]
    FieldCount {
        line: u64,
        expected: usize,
        found: usize,
    },
    #[error("line {line}: column {column}: invalid value {value:?}")]
    BadValue {
        line: u64,
        column: &'static str,
        value: String,
    },
    #[error("line {line}: exceeds {MAX_LINE_BYTES} bytes")]
    TooLong { line: u64 },
    #[error("line {line}: I/O: {error}")]
    Io { line: u64, error: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimeColumn {
    Seconds,
    Milliseconds,
}

#[derive(Debug, Clone)]
struct Layout {
    count: usize,
    application: usize,
    process_id: usize,
    swap_chain: usize,
    runtime: usize,
    sync_interval: usize,
    present_flags: usize,
    allows_tearing: Option<usize>,
    present_mode: Option<usize>,
    frame_type: Option<usize>,
    cpu_start: (usize, TimeColumn),
    between_presents: usize,
    until_displayed: Option<usize>,
    between_app_start: Option<usize>,
    cpu_busy: Option<usize>,
    cpu_wait: Option<usize>,
    gpu_latency: Option<usize>,
    gpu_time: Option<usize>,
    gpu_busy: Option<usize>,
    gpu_wait: Option<usize>,
}

fn parse_header(line: &str) -> Result<Layout, HeaderError> {
    let cols: Vec<&str> = line
        .trim_end_matches(['\r', '\n'])
        .trim_start_matches('\u{feff}')
        .split(',')
        .collect();
    let mut idx: HashMap<&str, usize> = HashMap::new();
    for (i, c) in cols.iter().enumerate() {
        if idx.insert(c, i).is_some() {
            return Err(HeaderError::DuplicateColumn((*c).to_owned()));
        }
    }
    if idx.contains_key("FrameTime") || idx.contains_key("CPUBusy") {
        return Err(HeaderError::Unsupported(
            "PresentMon --v2_metrics layout; run without it".into(),
        ));
    }
    if idx.contains_key("Dropped")
        || idx.contains_key("TimeInSeconds")
            && !idx.contains_key("CPUStartTimeInSeconds")
            && !idx.contains_key("CPUStartTimeInMs")
            && !idx.contains_key("CPUStartQPCTimeInMs")
    {
        return Err(HeaderError::Unsupported(
            "PresentMon 1.x / --v1_metrics layout".into(),
        ));
    }
    let req = |name: &'static str| {
        idx.get(name)
            .copied()
            .ok_or(HeaderError::MissingColumn(name))
    };
    let opt = |name: &str| idx.get(name).copied();
    let cpu_start = if let Some(i) = opt("CPUStartTimeInSeconds") {
        (i, TimeColumn::Seconds)
    } else if let Some(i) = opt("CPUStartTimeInMs").or_else(|| opt("CPUStartQPCTimeInMs")) {
        (i, TimeColumn::Milliseconds)
    } else if opt("CPUStartQPC").is_some() || opt("CPUStartDateTime").is_some() {
        return Err(HeaderError::Unsupported(
            "--qpc_time / --date_time CPU start columns".into(),
        ));
    } else {
        return Err(HeaderError::MissingColumn("CPUStartTimeInSeconds"));
    };
    Ok(Layout {
        count: cols.len(),
        application: req("Application")?,
        process_id: req("ProcessID")?,
        swap_chain: req("SwapChainAddress")?,
        runtime: req("PresentRuntime")?,
        sync_interval: req("SyncInterval")?,
        present_flags: req("PresentFlags")?,
        allows_tearing: opt("AllowsTearing"),
        present_mode: opt("PresentMode"),
        frame_type: opt("FrameType"),
        cpu_start,
        between_presents: req("MsBetweenPresents")?,
        until_displayed: opt("MsUntilDisplayed"),
        between_app_start: opt("MsBetweenAppStart"),
        cpu_busy: opt("MsCPUBusy"),
        cpu_wait: opt("MsCPUWait"),
        gpu_latency: opt("MsGPULatency"),
        gpu_time: opt("MsGPUTime"),
        gpu_busy: opt("MsGPUBusy"),
        gpu_wait: opt("MsGPUWait"),
    })
}

fn is_missing_token(v: &str) -> bool {
    let l = v.trim().to_ascii_lowercase();
    l == "na" || l.contains("nan") || l.contains("inf")
}

/// A duration column: missing -> None; negative or unparsable -> error.
fn duration(
    v: &str,
    line: u64,
    column: &'static str,
    zero_is_missing: bool,
) -> Result<Option<f64>, RowError> {
    if is_missing_token(v) {
        return Ok(None);
    }
    let x: f64 = v.trim().parse().map_err(|_| RowError::BadValue {
        line,
        column,
        value: v.to_owned(),
    })?;
    if !x.is_finite() || x < 0.0 {
        return Err(RowError::BadValue {
            line,
            column,
            value: v.to_owned(),
        });
    }
    Ok(if zero_is_missing && x == 0.0 {
        None
    } else {
        Some(x)
    })
}

fn parse_row(l: &Layout, text: &str, line: u64) -> Result<FrameRecord, RowError> {
    let f: Vec<&str> = text.trim_end_matches(['\r', '\n']).split(',').collect();
    if f.len() != l.count {
        return Err(RowError::FieldCount {
            line,
            expected: l.count,
            found: f.len(),
        });
    }
    let bad = |column: &'static str, v: &str| RowError::BadValue {
        line,
        column,
        value: v.to_owned(),
    };
    let get = |i: usize| f[i].trim();
    let swap = get(l.swap_chain);
    let swap_chain =
        u64::from_str_radix(swap.trim_start_matches("0x").trim_start_matches("0X"), 16)
            .map_err(|_| bad("SwapChainAddress", swap))?;
    let opt_dur = |i: Option<usize>,
                   column: &'static str,
                   zero_is_missing: bool|
     -> Result<Option<f64>, RowError> {
        i.map_or(Ok(None), |i| {
            duration(get(i), line, column, zero_is_missing)
        })
    };
    let between_presents = duration(get(l.between_presents), line, "MsBetweenPresents", false)?
        .filter(|v| *v > 0.0)
        .ok_or_else(|| bad("MsBetweenPresents", get(l.between_presents)))?;
    let start_raw = get(l.cpu_start.0);
    let start: f64 = start_raw
        .parse()
        .map_err(|_| bad("CPUStartTime", start_raw))?;
    if !start.is_finite() || start < 0.0 {
        return Err(bad("CPUStartTime", start_raw));
    }
    let until_displayed = opt_dur(l.until_displayed, "MsUntilDisplayed", false)?;
    let origin = match l.frame_type.map(get) {
        None => FrameOrigin::Untracked,
        Some("Application") => FrameOrigin::Application,
        Some("Unknown") | Some("") => FrameOrigin::Untracked,
        Some(other) => FrameOrigin::Generated(other.to_owned()),
    };
    Ok(FrameRecord {
        process_name: get(l.application).to_owned(),
        process_id: get(l.process_id)
            .parse()
            .map_err(|_| bad("ProcessID", get(l.process_id)))?,
        swap_chain,
        runtime: get(l.runtime).to_owned(),
        sync_interval: get(l.sync_interval)
            .parse()
            .map_err(|_| bad("SyncInterval", get(l.sync_interval)))?,
        present_flags: get(l.present_flags)
            .parse()
            .map_err(|_| bad("PresentFlags", get(l.present_flags)))?,
        present_mode: l.present_mode.map(|i| get(i).to_owned()),
        allows_tearing: match l.allows_tearing.map(get) {
            None => None,
            Some("1") => Some(true),
            Some("0") => Some(false),
            Some(v) => return Err(bad("AllowsTearing", v)),
        },
        origin,
        cpu_start_ms: match l.cpu_start.1 {
            TimeColumn::Seconds => start * 1000.0,
            TimeColumn::Milliseconds => start,
        },
        ms_between_presents: between_presents,
        ms_between_app_start: opt_dur(l.between_app_start, "MsBetweenAppStart", true)?,
        cpu_busy_ms: opt_dur(l.cpu_busy, "MsCPUBusy", true)?,
        cpu_wait_ms: opt_dur(l.cpu_wait, "MsCPUWait", true)?,
        gpu_latency_ms: opt_dur(l.gpu_latency, "MsGPULatency", false)?,
        gpu_time_ms: opt_dur(l.gpu_time, "MsGPUTime", false)?,
        gpu_busy_ms: opt_dur(l.gpu_busy, "MsGPUBusy", false)?,
        gpu_wait_ms: opt_dur(l.gpu_wait, "MsGPUWait", false)?,
        ms_until_displayed: until_displayed,
        displayed: l.until_displayed.map(|_| until_displayed.is_some()),
    })
}

/// Streaming reader over PresentMon CSV text.
#[derive(Debug)]
pub struct CsvReader<R: BufRead> {
    input: R,
    layout: Layout,
    line: u64,
    buf: String,
}

impl<R: BufRead> CsvReader<R> {
    pub fn new(mut input: R) -> Result<Self, HeaderError> {
        let mut header = String::new();
        let n = input
            .read_line(&mut header)
            .map_err(|e| HeaderError::Io(e.to_string()))?;
        if n == 0 || header.trim().is_empty() {
            return Err(HeaderError::Empty);
        }
        Ok(Self {
            input,
            layout: parse_header(&header)?,
            line: 1,
            buf: String::new(),
        })
    }
}

impl<R: BufRead> Iterator for CsvReader<R> {
    type Item = Result<FrameRecord, RowError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.buf.clear();
            self.line += 1;
            let line = self.line;
            let mut limited = (&mut self.input).take(MAX_LINE_BYTES as u64 + 1);
            match limited.read_line(&mut self.buf) {
                Ok(0) => return None,
                Ok(_) if self.buf.len() > MAX_LINE_BYTES => {
                    // Discard the rest of the oversized line.
                    let mut sink = String::new();
                    let _ = self.input.read_line(&mut sink);
                    return Some(Err(RowError::TooLong { line }));
                }
                Ok(_) if self.buf.trim().is_empty() => continue,
                Ok(_) => return Some(parse_row(&self.layout, &self.buf, line)),
                Err(e) => {
                    return Some(Err(RowError::Io {
                        line,
                        error: e.to_string(),
                    }))
                }
            }
        }
    }
}

/// Summary of a parsed capture: accepted frames plus rejected-row accounting
/// (rejected rows are reported, never silently dropped).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Capture {
    pub frames: Vec<FrameRecord>,
    pub rejected: Vec<RowError>,
}

pub fn parse_all<R: BufRead>(input: R) -> Result<Capture, HeaderError> {
    let mut cap = Capture::default();
    for r in CsvReader::new(input)? {
        match r {
            Ok(f) => cap.frames.push(f),
            Err(e) => cap.rejected.push(e),
        }
    }
    Ok(cap)
}

// ---------------------------------------------------------------- runner

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RunnerError {
    #[error("PresentMon executable not found or unreadable: {0}")]
    Missing(String),
    #[error("PresentMon executable hash {actual} does not match the pinned {expected}")]
    HashMismatch { expected: String, actual: String },
    #[error("invalid capture request: {0}")]
    BadRequest(String),
    #[error("failed to start PresentMon: {0}")]
    Spawn(String),
    #[error(transparent)]
    Header(#[from] HeaderError),
    #[error("PresentMon exited with {status}; stderr: {stderr}")]
    Exit { status: String, stderr: String },
}

/// A capture request. The executable is the owner-installed PresentMon
/// console app, pinned by SHA-256 so a replaced binary is never run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRequest {
    pub executable: PathBuf,
    pub expected_sha256: String,
    /// Target image name, e.g. "Game.exe".
    pub process_name: String,
    pub duration_seconds: u32,
    pub track_frame_type: bool,
}

/// ETW session name used for Torque captures (distinct from PresentMon's
/// default, so `--stop_existing_session` only ever stops our own session).
pub const SESSION_NAME: &str = "TorqueCapture";

fn valid_image_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 260
        && !s.starts_with('-')
        && s.to_ascii_lowercase().ends_with(".exe")
        && !s.chars().any(|c| {
            matches!(c, '/' | '\\' | ':' | '"' | '*' | '?' | '<' | '>' | '|') || c.is_control()
        })
}

/// Pure: the exact argument vector (flag names verified, see module docs).
pub fn build_args(req: &CaptureRequest) -> Result<Vec<String>, RunnerError> {
    if !valid_image_name(&req.process_name) {
        return Err(RunnerError::BadRequest(format!(
            "process name {:?} must be a bare .exe name",
            req.process_name
        )));
    }
    if req.duration_seconds == 0 || req.duration_seconds > 3600 {
        return Err(RunnerError::BadRequest(
            "duration must be 1..=3600 s".into(),
        ));
    }
    let mut a: Vec<String> = [
        "--process_name",
        &req.process_name,
        "--output_stdout",
        "--no_console_stats",
        "--session_name",
        SESSION_NAME,
        "--stop_existing_session",
        "--timed",
        &req.duration_seconds.to_string(),
        "--terminate_after_timed",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    if req.track_frame_type {
        a.push("--track_frame_type".into());
    }
    Ok(a)
}

pub fn sha256_file(path: &std::path::Path) -> Result<String, RunnerError> {
    let mut f = std::fs::File::open(path)
        .map_err(|e| RunnerError::Missing(format!("{}: {e}", path.display())))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| RunnerError::Missing(e.to_string()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Runs a timed capture and parses the CSV streamed on stdout. Blocks for
/// the capture duration. Requires the privileges PresentMon documents
/// (administrator or the "Performance Log Users" group).
pub fn run_capture(req: &CaptureRequest) -> Result<Capture, RunnerError> {
    let args = build_args(req)?;
    let actual = sha256_file(&req.executable)?;
    if !actual.eq_ignore_ascii_case(&req.expected_sha256) {
        return Err(RunnerError::HashMismatch {
            expected: req.expected_sha256.clone(),
            actual,
        });
    }
    let mut child = Command::new(&req.executable)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RunnerError::Spawn(e.to_string()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| RunnerError::Spawn("no stdout pipe".into()))?;
    let mut stderr_pipe = child.stderr.take();
    let stderr_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = stderr_pipe.as_mut() {
            let _ = p.take(64 * 1024).read_to_string(&mut s);
        }
        s
    });
    let parsed = parse_all(BufReader::new(stdout));
    let status = child
        .wait()
        .map_err(|e| RunnerError::Spawn(e.to_string()))?;
    let stderr = stderr_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(RunnerError::Exit {
            status: status.to_string(),
            stderr,
        });
    }
    Ok(parsed?)
}
