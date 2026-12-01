//! Replayable telemetry recordings (JSON Lines): a header, then frames and
//! system samples in capture order. Recording then replaying yields the same
//! values; simulated recordings are tagged and can never back a receipt.

use crate::frame::FrameRecord;
use crate::system::SystemSample;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use thiserror::Error;

pub const RECORDING_FORMAT: &str = "torque-telemetry-recording-v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    Real,
    Simulated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordingHeader {
    pub format: String,
    pub provenance: Provenance,
    /// Free-text source description (tool and version, or simulator scene).
    pub source: String,
    /// Ground-truth label for calibration fixtures (simulator scenes or
    /// owner-confirmed lab interventions); `None` for ordinary captures.
    pub ground_truth: Option<String>,
    /// VRAM budget/usage of the *target* process if a verified source exists
    /// (none does yet on Windows; see U-TEL-3). Simulator recordings set it.
    pub target_vram: Option<VramReading>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VramReading {
    pub usage_bytes: u64,
    pub budget_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    Header(RecordingHeader),
    Frame(FrameRecord),
    System(SystemSample),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    pub header: RecordingHeader,
    pub frames: Vec<FrameRecord>,
    pub system: Vec<SystemSample>,
}

#[derive(Debug, Error)]
pub enum RecordingError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("line {line}: {error}")]
    Parse { line: usize, error: String },
    #[error("first line must be a header with format {RECORDING_FORMAT}")]
    BadHeader,
    #[error("line {0}: second header")]
    DuplicateHeader(usize),
}

impl Recording {
    pub fn write_to<W: Write>(&self, mut w: W) -> Result<(), RecordingError> {
        let mut put = |l: &Line| -> Result<(), RecordingError> {
            serde_json::to_writer(&mut w, l).map_err(|e| RecordingError::Parse {
                line: 0,
                error: e.to_string(),
            })?;
            w.write_all(b"\n")?;
            Ok(())
        };
        put(&Line::Header(self.header.clone()))?;
        for f in &self.frames {
            put(&Line::Frame(f.clone()))?;
        }
        for s in &self.system {
            put(&Line::System(*s))?;
        }
        Ok(())
    }

    pub fn read_from<R: BufRead>(r: R) -> Result<Self, RecordingError> {
        let mut header = None;
        let mut frames = Vec::new();
        let mut system = Vec::new();
        for (i, line) in r.lines().enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let parsed: Line = serde_json::from_str(&line).map_err(|e| RecordingError::Parse {
                line: i + 1,
                error: e.to_string(),
            })?;
            match parsed {
                Line::Header(h) if header.is_none() && i == 0 => {
                    if h.format != RECORDING_FORMAT {
                        return Err(RecordingError::BadHeader);
                    }
                    header = Some(h);
                }
                Line::Header(_) if header.is_some() => {
                    return Err(RecordingError::DuplicateHeader(i + 1))
                }
                _ if header.is_none() => return Err(RecordingError::BadHeader),
                Line::Frame(f) => frames.push(f),
                Line::System(s) => system.push(s),
                Line::Header(_) => return Err(RecordingError::BadHeader),
            }
        }
        Ok(Self {
            header: header.ok_or(RecordingError::BadHeader)?,
            frames,
            system,
        })
    }
}
