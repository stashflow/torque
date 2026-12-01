use std::path::PathBuf;
use std::process::ExitCode;
use torque_dev::{check, new_feature, write_claims, NewFeature};
use torque_feature::IssueKind;

const USAGE: &str = "usage:
  torque-dev new-feature <id> --tier <safe|overlay|lab> --risk <R0|R1|R2> [--root <dir>]
  torque-dev check [--root <dir>]
  torque-dev claims [--root <dir>]";

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].as_str())
}

fn run(args: &[String]) -> Result<bool, String> {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    match args.first().map(String::as_str) {
        Some("new-feature") => {
            let id = args.get(1).filter(|a| !a.starts_with("--")).ok_or(USAGE)?;
            let created = new_feature(&NewFeature {
                root: &root,
                id,
                tier: flag(args, "--tier").ok_or(USAGE)?,
                risk: flag(args, "--risk").ok_or(USAGE)?,
            })?;
            for p in created {
                println!("created {}", p.display());
            }
            println!(
                "next: fill every UNKNOWN, then run `torque-dev claims` and `torque-dev check`"
            );
            Ok(true)
        }
        Some("check") => {
            let issues = check(&root)?;
            for i in &issues {
                let sev = if i.severity == IssueKind::Error {
                    "ERROR"
                } else {
                    "warning"
                };
                println!("{sev} [{}] {}", i.feature, i.message);
            }
            let errors = issues
                .iter()
                .filter(|i| i.severity == IssueKind::Error)
                .count();
            println!("{errors} error(s), {} warning(s)", issues.len() - errors);
            Ok(errors == 0)
        }
        Some("claims") => {
            println!("wrote {}", write_claims(&root)?.display());
            Ok(true)
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
