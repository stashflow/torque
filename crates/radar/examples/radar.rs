//! Lab tool for Bottleneck Radar (docs/LAB_PROTOCOL.md LAB-RADAR-1).
//!
//!   radar classify <thresholds-pack.json> <presentmon.csv> [window_frames]
//!   radar calibrate <manifest.json>
//!
//! Manifest: {"base_pack": "...", "window_frames": 600,
//!            "captures": [{"csv": "...", "truth": "gpu_bound", "split": "train"}, ...]}
//! Output is JSON on stdout. Nothing here changes the system.
use serde::Deserialize;
use std::io::BufReader;
use std::process::ExitCode;
use torque_profiles::{BuildContext, ProfilePack};
use torque_radar::calibration::{held_out, to_pack_entries, Grid, LabeledWindow};
use torque_radar::*;
use torque_telemetry::presentmon::parse_all;
use torque_telemetry::FrameRecord;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    base_pack: String,
    window_frames: usize,
    captures: Vec<CaptureEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureEntry {
    csv: String,
    truth: String,
    split: String,
}

fn thresholds(path: &str) -> Result<(RadarThresholds, ThresholdStatus), String> {
    let pack = ProfilePack::parse(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| e.to_string())?;
    RadarThresholds::from_pack(&pack, &BuildContext::default()).map_err(|e| e.to_string())
}

fn frames(csv: &str) -> Result<(Vec<FrameRecord>, usize), String> {
    let f = std::fs::File::open(csv).map_err(|e| format!("{csv}: {e}"))?;
    let cap = parse_all(BufReader::new(f)).map_err(|e| format!("{csv}: {e}"))?;
    Ok((cap.frames, cap.rejected.len()))
}

fn windows(frames: &[FrameRecord], n: usize) -> impl Iterator<Item = &[FrameRecord]> {
    frames.chunks(n.max(1)).filter(move |c| c.len() == n.max(1))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("classify") => {
            let (t, s) = thresholds(args.get(1).ok_or("missing pack")?)?;
            let (fr, rejected) = frames(args.get(2).ok_or("missing csv")?)?;
            let n = args.get(3).map_or(Ok(fr.len()), |v| v.parse().map_err(|_| "window_frames must be an integer".to_owned()))?;
            let results: Vec<RadarResult> = windows(&fr, n).map(|w| classify(&RadarInput { frames: w, vram: None }, &t, s)).collect();
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({"rejected_rows": rejected, "windows": results})).map_err(|e| e.to_string())?);
            Ok(())
        }
        Some("calibrate") => {
            let path = args.get(1).ok_or("missing manifest")?;
            let m: Manifest = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let (base, _) = thresholds(&m.base_pack)?;
            let (mut train, mut test) = (Vec::new(), Vec::new());
            for c in &m.captures {
                let truth = Bottleneck::parse(&c.truth).ok_or(format!("unknown truth label {}", c.truth))?;
                let (fr, _) = frames(&c.csv)?;
                let target = match c.split.as_str() {
                    "train" => &mut train,
                    "test" => &mut test,
                    other => return Err(format!("split must be train or test, got {other}")),
                };
                target.extend(windows(&fr, m.window_frames).map(|w| LabeledWindow { truth, frames: w.to_vec(), vram: None }));
            }
            let steps = |lo: f64, hi: f64, step: f64| -> Vec<f64> {
                let n = ((hi - lo) / step).round() as usize;
                (0..=n).map(|i| lo + step * i as f64).collect()
            };
            let grid = Grid {
                gpu_bound_busy_ratio: steps(0.6, 0.98, 0.02),
                cpu_bound_busy_ratio: steps(0.6, 0.98, 0.02),
                limited_max_busy_ratio: steps(0.2, 0.55, 0.05),
                pacing_cv: steps(0.1, 0.6, 0.05),
            };
            let rep = held_out(&train, &test, &base, &grid).ok_or("no valid threshold combination")?;
            let entries = to_pack_entries(&rep.thresholds, &format!("radar calibrate {path}"), "owner-lab", "UNKNOWN: date of run");
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "train_windows": train.len(), "test_windows": test.len(), "report": rep, "candidate_entries": entries
                }))
                .map_err(|e| e.to_string())?
            );
            Ok(())
        }
        _ => Err("usage: radar classify <pack.json> <capture.csv> [window_frames] | radar calibrate <manifest.json>".into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
