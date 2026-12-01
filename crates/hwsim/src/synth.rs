//! Deterministic synthetic frame traces with known bottlenecks, for
//! Bottleneck Radar tests and calibration-harness development. The shapes
//! are designed from the metric definitions (GPU-bound: GPU busy fills the
//! frame; CPU-bound: CPU busy fills it while the GPU waits; frame-limited:
//! both idle at a steady interval; pacing-bound: irregular intervals;
//! VRAM-bound: over-budget VRAM with spikes). They prove the procedure is
//! self-consistent, not that real games look like this.

use torque_telemetry::recording::{
    Provenance, Recording, RecordingHeader, VramReading, RECORDING_FORMAT,
};
use torque_telemetry::{FrameOrigin, FrameRecord};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    CpuBound,
    GpuBound,
    VramBound,
    PacingBound,
    FrameLimited,
}

impl SceneKind {
    pub const ALL: [SceneKind; 5] = [
        Self::CpuBound,
        Self::GpuBound,
        Self::VramBound,
        Self::PacingBound,
        Self::FrameLimited,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CpuBound => "cpu_bound",
            Self::GpuBound => "gpu_bound",
            Self::VramBound => "vram_bound",
            Self::PacingBound => "pacing_bound",
            Self::FrameLimited => "frame_limited",
        }
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }
}

/// Options for one trace.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynthOptions {
    pub frames: usize,
    pub seed: u64,
    /// Fraction of frames whose GPU metrics are missing (NaN in PresentMon).
    pub missing_gpu_fraction: f64,
    /// Insert one generated (frame-generation) frame after every rendered one.
    pub interleave_generated: bool,
}

impl Default for SynthOptions {
    fn default() -> Self {
        Self {
            frames: 600,
            seed: 1,
            missing_gpu_fraction: 0.02,
            interleave_generated: false,
        }
    }
}

pub fn synth_trace(kind: SceneKind, o: SynthOptions) -> Recording {
    let mut rng = Rng(o.seed ^ (kind as u64).wrapping_mul(0x1000_0001));
    let mut frames = Vec::with_capacity(o.frames * 2);
    let mut t = 0.0;
    for i in 0..o.frames {
        let (ft, gpu, cpu) = match kind {
            SceneKind::GpuBound => {
                let ft = rng.uniform(15.0, 17.5);
                (
                    ft,
                    ft * rng.uniform(0.92, 0.99),
                    ft * rng.uniform(0.30, 0.65),
                )
            }
            SceneKind::CpuBound => {
                let ft = rng.uniform(11.0, 13.0);
                (
                    ft,
                    ft * rng.uniform(0.25, 0.65),
                    ft * rng.uniform(0.90, 0.98),
                )
            }
            SceneKind::FrameLimited => {
                let ft = rng.uniform(16.55, 16.78);
                (
                    ft,
                    ft * rng.uniform(0.20, 0.45),
                    ft * rng.uniform(0.15, 0.40),
                )
            }
            SceneKind::PacingBound => {
                let ft = if i % 7 == 3 {
                    rng.uniform(30.0, 40.0)
                } else {
                    rng.uniform(9.0, 11.0)
                };
                (ft, rng.uniform(4.0, 6.5), rng.uniform(3.5, 6.0))
            }
            SceneKind::VramBound => {
                let ft = if i % 11 == 5 {
                    rng.uniform(40.0, 70.0)
                } else {
                    rng.uniform(15.0, 18.0)
                };
                (ft, rng.uniform(11.0, 14.0), rng.uniform(5.0, 8.0))
            }
        };
        let gpu_missing = rng.uniform(0.0, 1.0) < o.missing_gpu_fraction;
        let origin = if o.interleave_generated {
            FrameOrigin::Application
        } else {
            FrameOrigin::Untracked
        };
        frames.push(frame(t, ft, (!gpu_missing).then_some(gpu), cpu, origin));
        t += ft;
        if o.interleave_generated {
            // A generated frame: tiny CPU/GPU work, half the interval.
            frames.push(frame(
                t,
                ft / 2.0,
                Some(0.5),
                0.3,
                FrameOrigin::Generated("AMD AFMF".into()),
            ));
        }
    }
    Recording {
        header: RecordingHeader {
            format: RECORDING_FORMAT.into(),
            provenance: Provenance::Simulated,
            source: format!("hwsim synth {} seed {}", kind.label(), o.seed),
            ground_truth: Some(kind.label().into()),
            target_vram: (kind == SceneKind::VramBound).then_some(VramReading {
                usage_bytes: 9_400_000_000,
                budget_bytes: 8_000_000_000,
            }),
        },
        frames,
        system: Vec::new(),
    }
}

fn frame(start: f64, ft: f64, gpu: Option<f64>, cpu: f64, origin: FrameOrigin) -> FrameRecord {
    FrameRecord {
        process_name: "SimGame.exe".into(),
        process_id: 4242,
        swap_chain: 0x10,
        runtime: "DXGI".into(),
        sync_interval: 0,
        present_flags: 0,
        present_mode: Some("Hardware: Independent Flip".into()),
        allows_tearing: Some(true),
        origin,
        cpu_start_ms: (start * 1e4).round() / 1e4,
        ms_between_presents: ft,
        ms_between_app_start: Some(ft),
        cpu_busy_ms: Some(cpu),
        cpu_wait_ms: Some((ft - cpu).max(0.0)),
        gpu_latency_ms: Some(0.5),
        gpu_time_ms: gpu,
        gpu_busy_ms: gpu,
        gpu_wait_ms: gpu.map(|g| (ft - g).max(0.0)),
        ms_until_displayed: Some(ft + 2.0),
        displayed: Some(true),
    }
}
