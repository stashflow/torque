//! footprint_run <budget.json> <interval_ms> -- <command> [args...]
//! Runs a command, samples it until it exits, prints usage and verdicts as
//! JSON. Exit code 0 only if every metric has a budget and is within it.
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use torque_footprint::*;

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().collect();
    let sep = args
        .iter()
        .position(|a| a == "--")
        .ok_or("usage: footprint_run <budget.json> <interval_ms> -- <cmd> [args]")?;
    let [_, budget_path, interval] = &args[..sep] else {
        return Err("usage: footprint_run <budget.json> <interval_ms> -- <cmd> [args]".into());
    };
    let budget: Budget =
        serde_json::from_str(&std::fs::read_to_string(budget_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let interval = Duration::from_millis(
        interval
            .parse()
            .map_err(|_| "interval_ms must be an integer")?,
    );
    let cmd = args.get(sep + 1).ok_or("missing command")?;
    let start = Instant::now();
    let mut child = Command::new(cmd)
        .args(&args[sep + 2..])
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut samples = Vec::new();
    loop {
        let at_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        match sample_process(child.id(), at_ms) {
            Ok(s) => samples.push(s),
            Err(e) if samples.is_empty() => return Err(e.to_string()),
            Err(_) => {}
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        std::thread::sleep(interval);
    }
    let usage = summarize(&samples).map_err(|e| e.to_string())?;
    let verdicts = evaluate(&usage, &budget);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"budget": budget.name, "usage": usage, "verdicts": verdicts})
        )
        .map_err(|e| e.to_string())?
    );
    Ok(passes(&verdicts))
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
