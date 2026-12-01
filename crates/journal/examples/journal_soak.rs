//! LAB-JRN-1 harness (docs/LAB_PROTOCOL.md).
//!
//!   journal_soak append <path>   append records until killed; prints each
//!                                acknowledged (durable) sequence number
//!   journal_soak verify <path>   verify the chain and report the tail state
use std::io::Write;
use std::process::ExitCode;
use torque_journal::{FileStorage, Journal, RecordBody};

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let (mode, path) = match args.as_slice() {
        [_, mode, path] => (mode.as_str(), path.as_str()),
        _ => return Err("usage: journal_soak <append|verify> <path>".into()),
    };
    let storage = FileStorage::open(path).map_err(|e| e.to_string())?;
    let (mut journal, report) = Journal::open(storage).map_err(|e| e.to_string())?;
    println!(
        "opened: {} records verified, torn tail bytes truncated: {}, tail newline repaired: {}",
        report.records_verified, report.torn_tail_bytes_truncated, report.tail_newline_repaired
    );
    match mode {
        "verify" => Ok(()),
        "append" => {
            let session_id = journal.state().next_session_id;
            journal
                .append(RecordBody::SessionStart { session_id, at: 0 })
                .map_err(|e| e.to_string())?;
            let mut out = std::io::stdout().lock();
            loop {
                let seq = journal
                    .append(RecordBody::TxnApplied {
                        txn_id: u64::MAX,
                        at: 0,
                    })
                    .map_err(|e| e.to_string())?
                    .seq;
                writeln!(out, "acked seq {seq}").map_err(|e| e.to_string())?;
                out.flush().map_err(|e| e.to_string())?;
            }
        }
        other => Err(format!("unknown mode {other}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
