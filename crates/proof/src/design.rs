use serde::{Deserialize, Serialize};
use torque_stats::{BootstrapConfig, Direction, LowDefinition, SplitMix64};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Arm {
    /// Baseline (change reverted).
    A,
    /// Treatment (change applied).
    B,
}

/// Metrics computed per run from rendered frames after warm-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    AverageFps,
    Low1Fps,
    Low01Fps,
    FrameTimeVarianceMs2,
    /// Present-to-display latency (PresentMon MsUntilDisplayed), a proxy only:
    /// true input-to-photon latency needs lab hardware (A7, P4).
    DisplayLatencyProxyMs,
    /// Temperature at the end of the run, if a source exists.
    EndTemperatureC,
}

impl Metric {
    pub fn direction(self) -> Direction {
        match self {
            Self::AverageFps | Self::Low1Fps | Self::Low01Fps => Direction::HigherIsBetter,
            Self::FrameTimeVarianceMs2 | Self::DisplayLatencyProxyMs | Self::EndTemperatureC => {
                Direction::LowerIsBetter
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GuardMetric {
    pub metric: Metric,
    /// Largest tolerated worsening of the mean, percent of baseline.
    pub tolerance_percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Order {
    /// Each block runs A B B A: one pair per block, robust to linear drift.
    Abba,
    /// Each block runs A B or B A, chosen by a seeded coin.
    RandomizedPairs { seed: u64 },
}

/// Thermal gate (A7.1). Both bounds come from a profile pack; `None` means
/// unset, and the receipt then says thermal control was not verified.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ThermalGate {
    /// Do not start a run hotter than this.
    pub max_start_c: Option<f64>,
    /// Start temperature must be within this band of the first run's.
    pub match_band_c: Option<f64>,
    /// Cool-down attempts before giving up on a run.
    pub max_cooldowns: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub experiment_id: String,
    pub feature_id: String,
    pub scene: String,
    pub primary: Metric,
    pub guards: Vec<GuardMetric>,
    pub blocks: u32,
    pub order: Order,
    pub warmup_ms: f64,
    pub run_ms: f64,
    pub thermal: ThermalGate,
    pub low_definition: LowDefinition,
    pub bootstrap: BootstrapConfig,
}

impl Design {
    pub fn validate(&self) -> Result<(), String> {
        if self.blocks < 2 {
            return Err("need at least 2 blocks for a paired CI".into());
        }
        if !(self.warmup_ms >= 0.0 && self.run_ms > self.warmup_ms && self.run_ms.is_finite()) {
            return Err("run_ms must exceed warmup_ms".into());
        }
        if self.guards.iter().any(|g| {
            g.metric == self.primary
                || !(g.tolerance_percent >= 0.0 && g.tolerance_percent.is_finite())
        }) {
            return Err(
                "guards must differ from the primary metric and have non-negative tolerance".into(),
            );
        }
        if self.experiment_id.is_empty() || self.feature_id.is_empty() {
            return Err("ids must be set".into());
        }
        Ok(())
    }

    /// The run sequence, block by block.
    pub fn schedule(&self) -> Vec<Vec<Arm>> {
        let mut rng = match self.order {
            Order::RandomizedPairs { seed } => Some(SplitMix64::new(seed)),
            Order::Abba => None,
        };
        (0..self.blocks)
            .map(|_| match rng.as_mut().map(|r| r.below(2)) {
                None => vec![Arm::A, Arm::B, Arm::B, Arm::A],
                Some(0) => vec![Arm::A, Arm::B],
                Some(_) => vec![Arm::B, Arm::A],
            })
            .collect()
    }
}
