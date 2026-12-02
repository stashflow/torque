//! Discrete-event model of a CPU→GPU frame pipeline for Queue Zero tests.
//! CPU work C ms per frame; GPU work G ms; at most `max_queue` frames may be
//! submitted ahead of the GPU; an optional cap sets a minimum interval
//! between submissions. Fixture model, not a claim about any driver.

use torque_telemetry::{FrameOrigin, FrameRecord};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pipeline {
    pub cpu_ms: f64,
    pub gpu_ms: f64,
    pub max_queue: usize,
    pub noise: f64,
    pub seed: u64,
}

#[derive(Debug, Clone)]
pub struct PipelineSim {
    pub p: Pipeline,
    t_submit: f64,
    gpu_free: f64,
    starts: std::collections::VecDeque<f64>,
    rng: u64,
}

impl PipelineSim {
    pub fn new(p: Pipeline) -> Self {
        Self {
            p,
            t_submit: 0.0,
            gpu_free: 0.0,
            starts: Default::default(),
            rng: p.seed,
        }
    }

    fn jitter(&mut self) -> f64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let u = ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
        1.0 + self.p.noise * (2.0 * u - 1.0)
    }

    /// Runs `n` frames with an optional cap (FPS) and returns PresentMon-like
    /// records.
    pub fn run(&mut self, n: usize, cap_fps: Option<f64>) -> Vec<FrameRecord> {
        let min_interval = cap_fps.filter(|c| *c > 0.0).map_or(0.0, |c| 1000.0 / c);
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let c = self.p.cpu_ms * self.jitter();
            let g = self.p.gpu_ms * self.jitter();
            // Frames whose GPU work has not started by now still occupy the queue.
            let cpu_start = self.t_submit;
            let mut submit = (cpu_start + c).max(self.t_submit + min_interval);
            while self.starts.len() >= self.p.max_queue {
                let oldest = self.starts.pop_front().unwrap_or(submit);
                submit = submit.max(oldest);
            }
            self.starts.retain(|s| *s > submit);
            let gpu_start = submit.max(self.gpu_free);
            let gpu_end = gpu_start + g;
            self.gpu_free = gpu_end;
            self.starts.push_back(gpu_start);
            let between = submit
                - out
                    .last()
                    .map_or(submit - min_interval.max(c), |f: &FrameRecord| {
                        f.cpu_start_ms + f.cpu_busy_ms.unwrap_or(0.0)
                    });
            out.push(FrameRecord {
                process_name: "Pipeline.exe".into(),
                process_id: 7,
                swap_chain: 1,
                runtime: "DXGI".into(),
                sync_interval: 0,
                present_flags: 0,
                present_mode: None,
                allows_tearing: None,
                origin: FrameOrigin::Application,
                cpu_start_ms: cpu_start,
                ms_between_presents: between.max(0.001),
                ms_between_app_start: Some(submit - cpu_start),
                cpu_busy_ms: Some(submit - cpu_start),
                cpu_wait_ms: Some(0.0),
                gpu_latency_ms: Some(gpu_start - cpu_start),
                gpu_time_ms: Some(g),
                gpu_busy_ms: Some(g),
                gpu_wait_ms: Some(0.0),
                ms_until_displayed: Some(gpu_end - submit + 1.0),
                displayed: Some(true),
            });
            self.t_submit = submit;
        }
        out
    }
}
