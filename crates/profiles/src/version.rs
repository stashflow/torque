use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VersionError {
    #[error("version {0:?} is not dot-separated decimal integers")]
    Malformed(String),
    #[error("range is empty: min {min} is not below max {max}")]
    EmptyRange { min: String, max: String },
}

/// Dot-separated decimal version ("10.0.26100", "25.10.2"). Missing trailing
/// components compare as 0, so "1.2" == "1.2.0".
#[derive(Debug, Clone, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DottedVersion(Vec<u64>);

impl DottedVersion {
    pub fn parse(s: &str) -> Result<Self, VersionError> {
        if s.is_empty() || s.len() > 64 {
            return Err(VersionError::Malformed(s.to_owned()));
        }
        let parts = s
            .split('.')
            .map(|p| {
                if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                    Err(VersionError::Malformed(s.to_owned()))
                } else {
                    p.parse::<u64>()
                        .map_err(|_| VersionError::Malformed(s.to_owned()))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        if parts.len() > 8 {
            return Err(VersionError::Malformed(s.to_owned()));
        }
        Ok(Self(parts))
    }
}

impl TryFrom<String> for DottedVersion {
    type Error = VersionError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<DottedVersion> for String {
    fn from(v: DottedVersion) -> Self {
        v.to_string()
    }
}

impl fmt::Display for DottedVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u64::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

impl Ord for DottedVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.0.len().max(other.0.len());
        for i in 0..n {
            let a = self.0.get(i).copied().unwrap_or(0);
            let b = other.0.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for DottedVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for DottedVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

/// Half-open range `[min_inclusive, max_exclusive)`; either bound may be open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionRange {
    pub min_inclusive: Option<DottedVersion>,
    pub max_exclusive: Option<DottedVersion>,
}

impl VersionRange {
    pub fn validate(&self) -> Result<(), VersionError> {
        if let (Some(a), Some(b)) = (&self.min_inclusive, &self.max_exclusive) {
            if a >= b {
                return Err(VersionError::EmptyRange {
                    min: a.to_string(),
                    max: b.to_string(),
                });
            }
        }
        Ok(())
    }

    pub fn contains(&self, v: &DottedVersion) -> bool {
        self.min_inclusive.as_ref().is_none_or(|m| v >= m)
            && self.max_exclusive.as_ref().is_none_or(|m| v < m)
    }
}
