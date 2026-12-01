//! Closed claims vocabulary (A7.5, D3.1 `claims_allowed`) and a copy screen.
//!
//! Features, findings and rules may only declare claims from [`Claim`]. The
//! copy screen rejects marketing language that no claim can justify, and
//! FPS wording unless a rendered-FPS claim is allowed.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Claim {
    /// Reports a finding; claims no improvement.
    DiagnosticOnly,
    /// Measured change in rendered FPS with a confidence interval.
    RenderedFpsMeasured,
    /// Measured change in 1%/0.1% lows (definition labeled).
    LowsMeasured,
    FrameTimeConsistencyMeasured,
    LatencyProxyMeasured,
    StutterCountMeasured,
    LoadTimeMeasured,
    PingJitterMeasured,
    /// Displayed FPS including generated frames, always labeled GENERATED.
    DisplayedFpsGeneratedLabeled,
    /// Measured free-space change on the volume after purge (Clean Sweep).
    DiskSpaceFreedMeasured,
    /// The product's own measured overhead.
    OverheadMeasured,
}

impl Claim {
    pub const ALL: &'static [Claim] = &[
        Claim::DiagnosticOnly,
        Claim::RenderedFpsMeasured,
        Claim::LowsMeasured,
        Claim::FrameTimeConsistencyMeasured,
        Claim::LatencyProxyMeasured,
        Claim::StutterCountMeasured,
        Claim::LoadTimeMeasured,
        Claim::PingJitterMeasured,
        Claim::DisplayedFpsGeneratedLabeled,
        Claim::DiskSpaceFreedMeasured,
        Claim::OverheadMeasured,
    ];
}

impl fmt::Display for Claim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        f.write_str(&s)
    }
}

/// Phrases no Torque copy may use, whatever its claims (scareware/placebo
/// language; D2.1 rule 9, E2).
pub const BANNED_PHRASES: &[&str] = &[
    "boost",
    "speed up",
    "speeds up",
    "optimize your pc",
    "optimise your pc",
    "supercharge",
    "turbo",
    "free fps",
    "instant fps",
    "issues found",
    "junk detected",
    "your pc is at risk",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyViolation {
    BannedPhrase(&'static str),
    FpsWithoutRenderedFpsClaim,
    GeneratedFramesUnlabeled,
}

/// Screens user-facing copy (English draft strings) against `claims_allowed`.
pub fn screen_copy(text: &str, claims_allowed: &[Claim]) -> Result<(), CopyViolation> {
    let lower = text.to_lowercase();
    if let Some(p) = BANNED_PHRASES.iter().find(|p| lower.contains(*p)) {
        return Err(CopyViolation::BannedPhrase(p));
    }
    let mentions_fps = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == "fps" || w == "framerate");
    if mentions_fps {
        let rendered = claims_allowed.contains(&Claim::RenderedFpsMeasured)
            || claims_allowed.contains(&Claim::LowsMeasured);
        let generated = claims_allowed.contains(&Claim::DisplayedFpsGeneratedLabeled);
        if !rendered && !generated {
            return Err(CopyViolation::FpsWithoutRenderedFpsClaim);
        }
        if generated && !rendered && !lower.contains("generated") {
            return Err(CopyViolation::GeneratedFramesUnlabeled);
        }
    }
    Ok(())
}
