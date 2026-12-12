//! `cortex-verify <proof.zip|proof.json> [--reveal <file>] [--text <file>] [--online] [--ca <pem>] [--json]`
//!
//! Exit codes (spec/06 §5.5): 0 valid, 1 invalid, 2 incomplete, 3 unreadable / usage, 4 unsupported.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line program prints its result"
)]

use cortex_verify::proof::{self, Options, Outcome};
use cortex_verify::tsa;
use std::process::ExitCode;

const USAGE: &str = "usage: cortex-verify <proof.zip|proof.json> [--reveal <file>] [--text <file>] [--online] [--ca <pem>] [--json]";

#[allow(clippy::too_many_lines, reason = "flat argument parsing and output")]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut opts = Options::default();
    let (mut json, mut file) = (false, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |flag: &str| it.next().ok_or_else(|| format!("{flag} needs a value"));
        let r: Result<(), String> = match a.as_str() {
            "--json" => {
                json = true;
                Ok(())
            }
            "--online" => {
                opts.online = proof::default_explorers();
                Ok(())
            }
            "--reveal" => val("--reveal")
                .and_then(|p| std::fs::read(p).map_err(|e| format!("{p}: {e}")))
                .map(|b| opts.reveal = Some(b)),
            "--text" => val("--text")
                .and_then(|p| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}")))
                .map(|t| opts.text = Some(t)),
            "--ca" => val("--ca")
                .and_then(|p| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}")))
                .and_then(|pem| tsa::anchors_from_pem(&pem, "custom").map_err(|e| e.to_string()))
                .map(|mut a| opts.extra_anchors.append(&mut a)),
            "--bitcoin-node" => Err("--bitcoin-node is not supported yet; use --online".into()),
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!("cortex-verify {}", cortex_verify::VERSION);
                return ExitCode::SUCCESS;
            }
            s if s.starts_with('-') => Err(format!("unknown option {s}")),
            s => {
                file = Some(s.to_string());
                Ok(())
            }
        };
        if let Err(e) = r {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(3);
        }
    }
    let Some(file) = file else {
        eprintln!("{USAGE}");
        return ExitCode::from(3);
    };
    let bytes = match std::fs::metadata(&file) {
        Ok(m) if m.len() > 64 * 1024 * 1024 => {
            eprintln!("{file}: file is too large to be a proof");
            return ExitCode::from(3);
        }
        Ok(_) => match std::fs::read(&file) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{file}: {e}");
                return ExitCode::from(3);
            }
        },
        Err(e) => {
            eprintln!("{file}: {e}");
            return ExitCode::from(3);
        }
    };
    let report = proof::verify(&bytes, &opts);
    if json {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("{e}"),
        }
    } else {
        for c in &report.checks {
            println!("{:<8}{:<4}{}", c.status.label(), c.id, c.detail);
        }
        println!();
        let line = match (report.result, &report.existed_no_later_than) {
            (Outcome::Valid, Some(t)) => {
                let how = report.attestations.first().map(|a| match a.bitcoin_height {
                    Some(h) => format!(" (OpenTimestamps, Bitcoin block {h})"),
                    None => format!(" (RFC 3161, {})", a.service),
                });
                format!(
                    "VALID  This entry existed no later than {t}{}.",
                    how.unwrap_or_default()
                )
            }
            (Outcome::Valid, None) | (Outcome::Incomplete, _) => {
                "INCOMPLETE  The package is intact, but no public time stamp could be confirmed."
                    .to_string()
            }
            (Outcome::Invalid, _) => "INVALID  The proof does not hold.".to_string(),
            (Outcome::Unreadable, _) => {
                "UNREADABLE  This is not a readable proof package.".to_string()
            }
            (Outcome::Unsupported, _) => {
                "UNSUPPORTED  This proof version is not supported.".to_string()
            }
        };
        println!("{line}");
    }
    ExitCode::from(report.result.exit_code())
}
