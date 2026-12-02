//! Torque desktop shell (Tauri 2), SIMULATOR ONLY.
//!
//! Hosts torque-service's JSON-RPC `Session` + `SimApp` in-process, the same
//! pair the headless contract client drives. Every actuator is backed by
//! `SimPlatform` and Clean Sweep works inside a temp sandbox, so nothing here
//! changes the real machine. The real transport (named pipe, U-API-1) is not
//! written; when it is, the worker thread becomes a pipe client and the UI is
//! unchanged.
//!
//! `SimApp` is not `Send` (Rc/RefCell, boxed engine traits), so the session
//! lives on one dedicated thread and requests reach it over a channel, much
//! like the future out-of-process service.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use torque_service::{Session, SimApp};

const RULES: &str = include_str!("../../../../features/rig-doctor/rules.json");
/// Product strings keyed by why_key/advice_key; the single source of truth.
const STRINGS_EN: &str = include_str!("../../../../resources/strings/en.json");

/// A request line and where to send the reply lines.
type Job = (String, Sender<Vec<String>>);

struct Worker {
    tx: Mutex<Sender<Job>>,
    next_id: Mutex<u64>,
}

/// Sends one JSON-RPC request; returns the event notifications followed by
/// the response, each parsed as JSON.
#[tauri::command]
fn rpc(worker: tauri::State<'_, Worker>, method: String, params: Value) -> Result<Vec<Value>, String> {
    let id = {
        let mut n = worker.next_id.lock().map_err(|_| "poisoned".to_string())?;
        *n += 1;
        *n
    };
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    let (reply_tx, reply_rx) = channel();
    worker
        .tx
        .lock()
        .map_err(|_| "poisoned".to_string())?
        .send((line, reply_tx))
        .map_err(|_| "simulator thread has stopped".to_string())?;
    reply_rx
        .recv()
        .map_err(|_| "simulator thread has stopped".to_string())?
        .iter()
        .map(|l| serde_json::from_str(l).map_err(|e| e.to_string()))
        .collect()
}

/// Product strings (resources/strings/en.json) plus the advice key each
/// rig-doctor rule points at, so the UI never hard-codes finding text.
#[tauri::command]
fn catalog() -> Result<Value, String> {
    let strings: Value = serde_json::from_str(STRINGS_EN).map_err(|e| e.to_string())?;
    let rules: Value = serde_json::from_str(RULES).map_err(|e| e.to_string())?;
    let advice: serde_json::Map<String, Value> = rules["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some((
                r["id"].as_str()?.to_owned(),
                r["action"]["advice_key"].clone(),
            ))
        })
        .collect();
    Ok(json!({"strings": strings, "advice_by_rule": advice, "version": env!("CARGO_PKG_VERSION")}))
}

fn start_session() -> Result<Session, String> {
    let sandbox = std::env::temp_dir().join(format!("torque-desktop-sim-{}", std::process::id()));
    std::fs::create_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    let token = format!("in-process-{}", std::process::id());
    let mut session = Session::new(SimApp::new(&sandbox, RULES)?, &token);
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "session.hello",
        "params": {"token": token, "api_version": {"major": 1, "minor": 0}}})
    .to_string();
    let out = session.handle_line(&hello);
    let resp: Value = serde_json::from_str(out.last().ok_or("no hello response")?)
        .map_err(|e| e.to_string())?;
    if resp["result"]["result"] != "accepted" {
        return Err(format!("session.hello rejected: {resp}"));
    }
    Ok(session)
}

/// Starts the session thread; returns once the session is up (or failed).
fn spawn_worker() -> Result<Worker, String> {
    let (tx, rx) = channel::<Job>();
    let (ready_tx, ready_rx) = channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("torque-sim".into())
        .spawn(move || {
            let mut session = match start_session() {
                Ok(s) => {
                    let _ = ready_tx.send(Ok(()));
                    s
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            for (line, reply) in rx {
                let _ = reply.send(session.handle_line(&line));
            }
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|_| "simulator thread exited".to_string())??;
    Ok(Worker {
        tx: Mutex::new(tx),
        next_id: Mutex::new(1),
    })
}

fn main() {
    let worker = match spawn_worker() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("torque-desktop: simulator failed to start: {e}");
            std::process::exit(2);
        }
    };
    tauri::Builder::default()
        .manage(worker)
        .invoke_handler(tauri::generate_handler![rpc, catalog])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            eprintln!("torque-desktop: {e}");
            std::process::exit(1);
        });
}
