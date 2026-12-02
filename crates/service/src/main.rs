//! torque-service --simulator --socket <path> --token-file <path> --sandbox <dir> --rig-rules <file>
//!
//! P13 ships simulator mode over a Unix-domain socket for UI development on
//! Linux/macOS. The Windows named-pipe transport with its DACL is not written
//! yet (U-API-1); on Windows the binary exits with that message.
use std::process::ExitCode;

#[cfg(unix)]
fn arg(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

#[cfg(unix)]
fn run(args: &[String]) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::UnixListener;
    use torque_service::{Session, SimApp};
    if !args.iter().any(|a| a == "--simulator") {
        return Err("only --simulator mode exists in this build".into());
    }
    let socket = arg(args, "--socket").ok_or("--socket required")?;
    let token_file = arg(args, "--token-file").ok_or("--token-file required")?;
    let sandbox = arg(args, "--sandbox").ok_or("--sandbox required")?;
    let rules = std::fs::read_to_string(arg(args, "--rig-rules").ok_or("--rig-rules required")?)
        .map_err(|e| e.to_string())?;
    let mut raw = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut raw))
        .map_err(|e| e.to_string())?;
    let token = hex::encode(raw);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&token_file)
        .map_err(|e| format!("{token_file}: {e}"))?;
    f.write_all(token.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&sandbox).map_err(|e| e.to_string())?;
    let guard = torque_guardian::boot::BootGuard::new(
        &std::path::Path::new(&sandbox).join("boot-guard.json"),
        3,
    );
    let decision = guard.on_start();
    let mut sim = SimApp::new(std::path::Path::new(&sandbox), &rules)?;
    if decision != torque_guardian::boot::BootDecision::Start {
        sim.trip_breaker()?;
        eprintln!(
            "torque-service: crash-loop breaker active ({decision:?}); optimizations disabled"
        );
    }
    let mut app = Some(sim);
    let listener = UnixListener::bind(&socket).map_err(|e| format!("{socket}: {e}"))?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    eprintln!("torque-service (SIMULATED) listening on {socket}");
    guard.mark_healthy();
    for stream in listener.incoming() {
        let stream = stream.map_err(|e| e.to_string())?;
        let mut session = Session::new(app.take().ok_or("internal: app missing")?, &token);
        let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            for out in session.handle_line(&line) {
                if writer
                    .write_all(out.as_bytes())
                    .and_then(|()| writer.write_all(b"\n"))
                    .is_err()
                {
                    break;
                }
            }
        }
        app = Some(session.app);
    }
    Ok(())
}

#[cfg(not(unix))]
fn run(_args: &[String]) -> Result<(), String> {
    Err(
        "the Windows named-pipe transport is not implemented yet (docs/UNVERIFIED.md U-API-1)"
            .into(),
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
