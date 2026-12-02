//! Timeline record/replay (E6): every request, response and event line in
//! order. Simulator sessions are deterministic, so recording the same flow
//! twice yields identical bytes, and a recorded timeline can drive a UI
//! without a backend.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Request,
    Response,
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub seq: u64,
    pub direction: Direction,
    pub line: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    pub entries: Vec<Entry>,
}

impl Timeline {
    pub fn push(&mut self, direction: Direction, line: &str) {
        let seq = self.entries.len() as u64;
        self.entries.push(Entry {
            seq,
            direction,
            line: line.to_owned(),
        });
    }

    pub fn to_jsonl(&self) -> String {
        self.entries
            .iter()
            .map(|e| serde_json::to_string(e).unwrap_or_default() + "\n")
            .collect()
    }

    pub fn from_jsonl(s: &str) -> Result<Self, String> {
        let mut entries = Vec::new();
        for (i, l) in s.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            let e: Entry = serde_json::from_str(l).map_err(|e| format!("line {}: {e}", i + 1))?;
            if e.seq != i as u64 {
                return Err(format!("line {}: sequence gap", i + 1));
            }
            entries.push(e);
        }
        Ok(Self { entries })
    }

    /// The server-to-client lines a replay feeds to a UI, in order.
    pub fn outbound(&self) -> impl Iterator<Item = &str> {
        self.entries
            .iter()
            .filter(|e| e.direction != Direction::Request)
            .map(|e| e.line.as_str())
    }
}
