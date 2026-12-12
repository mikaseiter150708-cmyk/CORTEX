//! `cortex-demo [--seed N] [--records N] [--conversations N] [--out FILE]`
//!
//! Writes the demo corpus and prints its SHA-256. Same arguments, same hash.
//!
//! `cortex-demo chatgpt-export --out PATH [--size-mb N] [--seed N] [--zip]`
//!
//! Writes an invented `ChatGPT` export of about N MiB (default 1024) for the memory check of a
//! large import: a folder, or with `--zip` one ZIP file.

use std::io::Write;
use std::process::ExitCode;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// `cortex-demo chatgpt-export …`
fn chatgpt_export(args: &[String]) -> ExitCode {
    let mut err = std::io::stderr();
    let number = |name: &str, default: u64| -> Result<u64, String> {
        arg(args, name).map_or(Ok(default), |v| {
            v.parse().map_err(|_| format!("{name} needs a number"))
        })
    };
    let (seed, mb) = match (number("--seed", 20_261_203), number("--size-mb", 1024)) {
        (Ok(s), Ok(m)) => (s, m),
        (Err(e), _) | (_, Err(e)) => {
            let _ = writeln!(err, "cortex-demo: {e}");
            return ExitCode::from(1);
        }
    };
    let Some(out) = arg(args, "--out") else {
        let _ = writeln!(err, "cortex-demo: chatgpt-export needs --out PATH");
        return ExitCode::from(1);
    };
    let cfg = cortex_demo::chatgpt::ExportConfig {
        seed,
        bytes: mb.saturating_mul(1024 * 1024),
        zip: args.iter().any(|a| a == "--zip"),
    };
    match cortex_demo::chatgpt::write_chatgpt_export(&cfg, std::path::Path::new(&out)) {
        Ok(r) => {
            let _ = writeln!(
                std::io::stdout(),
                "{} conversations ({} with branches), {} messages, conversations.json {} bytes -> {out}\nsha256 {}",
                r.conversations, r.branched, r.messages, r.bytes, r.sha256
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            let _ = writeln!(err, "cortex-demo: cannot write {out}: {e}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("chatgpt-export") {
        return chatgpt_export(&args[1..]);
    }
    let mut cfg = cortex_demo::Config::default();
    let parse = |name: &str, default: u64| -> Result<u64, String> {
        arg(&args, name).map_or(Ok(default), |v| {
            v.parse().map_err(|_| format!("{name} needs a number"))
        })
    };
    let parsed = (|| -> Result<(), String> {
        cfg.seed = parse("--seed", cfg.seed)?;
        cfg.records =
            usize::try_from(parse("--records", cfg.records as u64)?).map_err(|e| e.to_string())?;
        cfg.conversations = usize::try_from(parse("--conversations", cfg.conversations as u64)?)
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    let mut err = std::io::stderr();
    if let Err(e) = parsed {
        let _ = writeln!(err, "cortex-demo: {e}");
        return ExitCode::from(1);
    }
    let out = arg(&args, "--out").unwrap_or_else(|| "demo/out/corpus.ndjson".into());
    let corpus = match cortex_demo::generate(&cfg) {
        Ok(c) => c,
        Err(e) => {
            let _ = writeln!(err, "cortex-demo: {e}");
            return ExitCode::from(70);
        }
    };
    if let Some(dir) = std::path::Path::new(&out).parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            let _ = writeln!(err, "cortex-demo: cannot create {}: {e}", dir.display());
            return ExitCode::from(1);
        }
    }
    if let Err(e) = std::fs::write(&out, &corpus.bytes) {
        let _ = writeln!(err, "cortex-demo: cannot write {out}: {e}");
        return ExitCode::from(1);
    }
    let mut stdout = std::io::stdout();
    let _ = writeln!(
        stdout,
        "{} records, {} conversations (user {}, assistant {}, machine {}) -> {out}\nsha256 {}",
        corpus.records,
        corpus.conversations,
        corpus.by_speaker[0],
        corpus.by_speaker[1],
        corpus.by_speaker[2],
        corpus.sha256
    );
    ExitCode::SUCCESS
}
