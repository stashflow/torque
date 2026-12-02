//! Side Panel data stream (a separate window, never an in-game overlay):
//! downsamples frames to fixed buckets for `telemetry_frame_sample` events
//! (E6), keeping the worst frame of each bucket so stutters stay visible.

use torque_api::{Event, Provenance};
use torque_telemetry::FrameRecord;

pub fn downsample(frames: &[FrameRecord], bucket_ms: f64, provenance: Provenance) -> Vec<Event> {
    if !(bucket_ms.is_finite() && bucket_ms > 0.0) || frames.is_empty() {
        return Vec::new();
    }
    let t0 = frames[0].cpu_start_ms;
    let mut out: Vec<Event> = Vec::new();
    let mut bucket = None::<(u64, f64, Option<f64>)>;
    for f in frames.iter().filter(|f| f.is_rendered() != Some(false)) {
        let b = ((f.cpu_start_ms - t0) / bucket_ms).floor().max(0.0) as u64;
        match &mut bucket {
            Some((cur, worst, disp)) if *cur == b => {
                *worst = worst.max(f.ms_between_presents);
                *disp = disp.or(f.ms_until_displayed);
            }
            _ => {
                if let Some((cur, worst, _)) = bucket.take() {
                    out.push(sample(cur, bucket_ms, worst, provenance));
                }
                bucket = Some((b, f.ms_between_presents, f.ms_until_displayed));
            }
        }
    }
    if let Some((cur, worst, _)) = bucket {
        out.push(sample(cur, bucket_ms, worst, provenance));
    }
    out
}

fn sample(bucket: u64, bucket_ms: f64, worst: f64, provenance: Provenance) -> Event {
    Event::TelemetryFrameSample {
        t_ms: (bucket as f64 * bucket_ms) as u64,
        rendered_frame_time_ms: worst,
        displayed_frame_time_ms: None,
        provenance,
    }
}
