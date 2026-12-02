use crate::design::{Arm, Design, Metric};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;
use torque_stats::FrameTimes;
use torque_telemetry::FrameRecord;

/// What one run produced.
#[derive(Debug, Clone, PartialEq)]
pub struct RunCapture {
    pub frames: Vec<FrameRecord>,
    pub start_temperature_c: Option<f64>,
    pub end_temperature_c: Option<f64>,
    /// The target crashed or a driver timeout (TDR) occurred during the run.
    pub crashed: bool,
}

/// A bench: a real game/scene or the simulator. `set_arm` must go through the
/// journaled engine (apply for B, revert for A); the runner never changes
/// system state itself.
pub trait Bench {
    fn set_arm(&mut self, arm: Arm) -> Result<(), String>;
    fn temperature_c(&mut self) -> Option<f64>;
    fn cool_down(&mut self);
    fn run(&mut self, duration_ms: f64) -> Result<RunCapture, String>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSummary {
    pub block: u32,
    pub arm: Arm,
    pub values: BTreeMap<Metric, f64>,
    pub frames_used: usize,
    pub start_temperature_c: Option<f64>,
    pub crashed: bool,
    pub cooldowns: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThermalControl {
    /// Every run started inside the configured gate.
    Verified,
    /// No temperature source, or the gate is unset in the pack.
    NotVerified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameScope {
    /// Generated frames were tracked and excluded.
    RenderedOnly,
    /// Frame type was not tracked; rendered and generated cannot be separated.
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunLog {
    pub runs: Vec<RunSummary>,
    pub thermal: ThermalControl,
    pub frame_scope: FrameScope,
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum RunError {
    #[error("invalid design: {0}")]
    Design(String),
    #[error("bench: {0}")]
    Bench(String),
    #[error("run {block}/{arm:?} never met the thermal gate after {cooldowns} cool-downs")]
    Thermal {
        block: u32,
        arm: Arm,
        cooldowns: u32,
    },
    #[error("run {block}/{arm:?}: too few frames after warm-up ({frames})")]
    TooFewFrames { block: u32, arm: Arm, frames: usize },
}

/// Pure: per-run metric values from frames after warm-up.
pub fn summarize_run(
    frames: &[FrameRecord],
    warmup_ms: f64,
    capture: &RunCapture,
    def: torque_stats::LowDefinition,
) -> Option<(BTreeMap<Metric, f64>, usize, bool)> {
    let t0 = frames.first()?.cpu_start_ms;
    let tracked = frames.iter().any(|f| f.is_rendered().is_some());
    let kept: Vec<&FrameRecord> = frames
        .iter()
        .filter(|f| f.cpu_start_ms - t0 >= warmup_ms)
        .filter(|f| !tracked || f.is_rendered() == Some(true))
        .collect();
    let ft = FrameTimes::new(kept.iter().map(|f| f.ms_between_presents).collect()).ok()?;
    if ft.len() < 100 {
        return None;
    }
    let mut v = BTreeMap::new();
    v.insert(Metric::AverageFps, ft.average_fps());
    v.insert(Metric::Low1Fps, ft.low_fps(1.0, def).ok()?);
    v.insert(Metric::Low01Fps, ft.low_fps(0.1, def).ok()?);
    v.insert(Metric::FrameTimeVarianceMs2, ft.frame_time_variance());
    let lat: Vec<f64> = kept.iter().filter_map(|f| f.ms_until_displayed).collect();
    if lat.len() * 2 >= kept.len() {
        v.insert(
            Metric::DisplayLatencyProxyMs,
            lat.iter().sum::<f64>() / lat.len() as f64,
        );
    }
    if let Some(t) = capture.end_temperature_c.filter(|t| t.is_finite()) {
        v.insert(Metric::EndTemperatureC, t);
    }
    Some((v, ft.len(), tracked))
}

/// Executes the design. Leaves the bench in arm A at the end, even on error
/// after the first arm switch.
pub fn run_experiment(design: &Design, bench: &mut dyn Bench) -> Result<RunLog, RunError> {
    design.validate().map_err(RunError::Design)?;
    let result = run_inner(design, bench);
    let restore = bench.set_arm(Arm::A).map_err(RunError::Bench);
    let log = result?;
    restore?;
    Ok(log)
}

fn run_inner(design: &Design, bench: &mut dyn Bench) -> Result<RunLog, RunError> {
    let gate = design.thermal;
    let gate_set = gate.max_start_c.is_some() || gate.match_band_c.is_some();
    let mut thermal_ok = gate_set;
    let mut first_start: Option<f64> = None;
    let mut all_tracked = true;
    let mut runs = Vec::new();
    for (block, arms) in design.schedule().into_iter().enumerate() {
        let block = u32::try_from(block).unwrap_or(u32::MAX);
        for arm in arms {
            bench.set_arm(arm).map_err(RunError::Bench)?;
            let mut cooldowns = 0;
            loop {
                let t = bench.temperature_c();
                let Some(t) = t.filter(|t| t.is_finite()) else {
                    thermal_ok = false;
                    break;
                };
                let base = *first_start.get_or_insert(t);
                let hot = gate.max_start_c.is_some_and(|m| t > m);
                let off = gate.match_band_c.is_some_and(|b| (t - base).abs() > b);
                if !(hot || off) {
                    break;
                }
                if cooldowns >= gate.max_cooldowns {
                    return Err(RunError::Thermal {
                        block,
                        arm,
                        cooldowns,
                    });
                }
                bench.cool_down();
                cooldowns += 1;
            }
            let cap = bench.run(design.run_ms).map_err(RunError::Bench)?;
            let (values, frames_used, tracked) =
                summarize_run(&cap.frames, design.warmup_ms, &cap, design.low_definition).ok_or(
                    RunError::TooFewFrames {
                        block,
                        arm,
                        frames: cap.frames.len(),
                    },
                )?;
            all_tracked &= tracked;
            runs.push(RunSummary {
                block,
                arm,
                values,
                frames_used,
                start_temperature_c: cap.start_temperature_c,
                crashed: cap.crashed,
                cooldowns,
            });
        }
    }
    Ok(RunLog {
        runs,
        thermal: if thermal_ok {
            ThermalControl::Verified
        } else {
            ThermalControl::NotVerified
        },
        frame_scope: if all_tracked {
            FrameScope::RenderedOnly
        } else {
            FrameScope::Untracked
        },
    })
}
