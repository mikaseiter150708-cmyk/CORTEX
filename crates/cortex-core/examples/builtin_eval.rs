//! Measure one model file for the built-in AI (spec 22 §2, §6) — the tool the catalogue's numbers
//! come from. Runs the throughput benchmark and the eval set through `cortex-llm`, samples the
//! helper's memory, and writes a report:
//!
//! ```text
//! cargo run --release -p cortex-core --example builtin_eval -- \
//!   --helper target/release/cortex-llm --model .dev-home/models/X.gguf --template chatml \
//!   [--prefix '<think>\n\n</think>\n\n'] [--ctx 8192] [--kv-q8] [--tasks classify,facts] \
//!   [--limit 20] [--dir other/cases] --name qwen3.5-9b --out crates/cortex-core/tests/eval/builtin/results/x.json
//! ```
//!
//! Only invented eval cases go to the model; no record is opened.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::map_unwrap_or,
    reason = "a measuring tool run by hand"
)]

use cortex_core::eval_builtin::{self, RunReport};
use cortex_core::llm::builtin::{
    BuiltinProvider, BuiltinTokens, Helper, HelperSpec, Memory, SystemMemory,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter()
        .position(|a| a == k)
        .and_then(|i| args.get(i + 1).cloned())
}

/// Resident memory of a process in bytes (`ps`).
fn rss(pid: u32) -> Option<u64> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u64>()
        .ok()
        .map(|kb| kb * 1024)
}

/// `phys_footprint` of a process in bytes (`footprint` tool of macOS).
fn footprint(pid: u32) -> Option<u64> {
    let out = std::process::Command::new("/usr/bin/footprint")
        .args(["-p", &pid.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // "... Footprint: 412 MB" or "phys_footprint: 412 MB"
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.split("Footprint:").nth(1) {
            let mut it = rest.split_whitespace();
            let n: f64 = it.next()?.replace(',', "").parse().ok()?;
            let unit = it.next().unwrap_or("B");
            let mul = match unit {
                "KB" => 1024.0,
                "MB" => 1024.0 * 1024.0,
                "GB" => 1024.0 * 1024.0 * 1024.0,
                _ => 1.0,
            };
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "bytes"
            )]
            return Some((n * mul) as u64);
        }
    }
    None
}

/// `--rescore <report.json>`: score the stored answers of a run again against the current gold
/// labels (after a spot-check correction of a label) and write the report back. Nothing runs.
fn rescore(path: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut r: RunReport = serde_json::from_str(&text).unwrap();
    let cases = eval_builtin::load(&eval_builtin::default_dir(), &[], None).unwrap();
    for o in &mut r.cases {
        let c = cases
            .iter()
            .find(|c| c.id == o.id)
            .expect("case of the report");
        let (tp, fp, fn_) = eval_builtin::score(c, &o.output);
        o.tp = tp;
        o.fp = fp;
        o.fn_ = fn_;
    }
    r.tasks = eval_builtin::summarize(&r.cases);
    for (t, sc) in &mut r.tasks {
        let (q, note) = eval_builtin::decide(t, sc);
        sc.quality = q;
        sc.note = note;
        eprintln!("{t}: f1 {:?} -> {:?} ({})", sc.f1, sc.quality, sc.note);
    }
    std::fs::write(path, serde_json::to_string_pretty(&r).unwrap()).unwrap();
}

/// `--no-memory-check`: a measuring run on a busy development Mac loads the model even when
/// spec 22 §5 would make a job wait (the tool reports what it saw; the product never skips it).
struct Measuring;
impl Memory for Measuring {
    fn free(&self) -> Option<u64> {
        Some(u64::MAX / 4)
    }
    fn under_pressure(&self) -> bool {
        false
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(p) = arg(&args, "--rescore") {
        rescore(&p);
        return;
    }
    let helper = PathBuf::from(arg(&args, "--helper").expect("--helper"));
    let model = PathBuf::from(arg(&args, "--model").expect("--model"));
    let name = arg(&args, "--name").unwrap_or_else(|| "model".into());
    let model_bytes = std::fs::metadata(&model).map(|m| m.len()).unwrap_or(0);
    let spec = HelperSpec {
        program: helper,
        model,
        model_bytes,
        model_name: name.clone(),
        n_ctx: arg(&args, "--ctx").map_or(8192, |v| v.parse().unwrap()),
        template: arg(&args, "--template").unwrap_or_else(|| "chatml".into()),
        assistant_prefix: arg(&args, "--prefix")
            .unwrap_or_default()
            .replace("\\n", "\n"),
        kv_q8: args.iter().any(|a| a == "--kv-q8"),
        batch: arg(&args, "--batch").map_or(512, |v| v.parse().unwrap()),
        idle_s: 600,
        extra_args: vec!["--no-pressure-exit".into()],
        env: Vec::new(),
    };
    let tasks: Vec<String> = arg(&args, "--tasks")
        .map(|t| t.split(',').map(String::from).collect())
        .unwrap_or_default();
    let limit = arg(&args, "--limit").map(|v| v.parse().unwrap());
    // `--dir` reads the cases from elsewhere (scripts/builtin_distinct_cases.py writes 1,000
    // distinct classify cases for spec 22 test 5)
    let dir = arg(&args, "--dir").map_or_else(eval_builtin::default_dir, PathBuf::from);
    let cases = eval_builtin::load(&dir, &tasks, limit).unwrap();
    let free_at_start = SystemMemory.free();
    eprintln!(
        "free + purgeable memory at start: {:.1} GB (spec 22 §5 needs model + 1.5 GB = {:.1} GB)",
        free_at_start.unwrap_or(0) as f64 / 1e9,
        (model_bytes + cortex_core::models::MEMORY_MARGIN) as f64 / 1e9
    );
    let mem: Arc<dyn Memory> = if args.iter().any(|a| a == "--no-memory-check") {
        Arc::new(Measuring)
    } else {
        Arc::new(SystemMemory)
    };
    let h = Arc::new(Helper::new(spec, mem));
    let p = BuiltinProvider::new(h.clone());
    let bench = if args.iter().any(|a| a == "--no-bench") {
        None
    } else {
        let b = eval_builtin::bench(&p).expect("bench");
        eprintln!(
            "bench: load {:.1} s, in {:.0} tok/s, out {:.1} tok/s, {:.1} words/s",
            b.load_s, b.tokens_in_per_s, b.tokens_out_per_s, b.words_per_s
        );
        Some(b)
    };
    // memory sampler: the helper's footprint and resident size
    let stop = Arc::new(AtomicBool::new(false));
    let peak = Arc::new(Mutex::new((0u64, 0u64)));
    let sampler = {
        let (stop, peak, h) = (stop.clone(), peak.clone(), h.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                if let Some(pid) = h.pid() {
                    let f = footprint(pid).unwrap_or(0);
                    let r = rss(pid).unwrap_or(0);
                    let mut g = peak.lock().unwrap();
                    g.0 = g.0.max(f);
                    g.1 = g.1.max(r);
                }
                std::thread::sleep(std::time::Duration::from_millis(1000));
            }
        })
    };
    let tok = BuiltinTokens(&p);
    let t0 = std::time::Instant::now();
    // `--repeat N` (JSON runs, spec 22 test 5): the cases N times, each round in a fresh scratch
    // record, so no answer comes from the cache
    let repeat: usize = arg(&args, "--repeat").map_or(1, |v| v.parse().unwrap());
    let mut outcomes = Vec::new();
    for round in 0..repeat {
        if repeat > 1 {
            eprintln!("round {} of {repeat}", round + 1);
        }
        let got = eval_builtin::run_all(&p, &tok, &cases, &mut |i, n, o| {
            eprintln!(
                "[{i}/{n}] {} {:.1} s tp {} fp {} fn {} json {}/{} quotes {}/{} raw {}/{}{}",
                o.id,
                o.ms as f64 / 1000.0,
                o.tp,
                o.fp,
                o.fn_,
                o.valid,
                o.answers,
                o.quotes_ok,
                o.quotes,
                o.raw_quotes_ok,
                o.raw_quotes,
                o.fallback
                    .as_deref()
                    .map(|f| format!(" fallback {f}"))
                    .unwrap_or_default()
            );
            for e in &o.errors {
                eprintln!("    schema: {e}");
            }
        })
        .unwrap();
        outcomes.extend(got);
    }
    stop.store(true, Ordering::SeqCst);
    let _ = sampler.join();
    let (fp_peak, rss_peak) = *peak.lock().unwrap();
    let mut tasks = eval_builtin::summarize(&outcomes);
    for (t, sc) in &mut tasks {
        let (q, note) = eval_builtin::decide(t, sc);
        sc.quality = q;
        sc.note = note;
    }
    for (t, s) in &tasks {
        eprintln!(
            "{t}: cases {} f1 {:?} json {:?} quotes {:?} raw quotes {:?} s/case {:?} -> {:?} ({})",
            s.cases,
            s.f1,
            s.json_valid,
            s.quote_fidelity,
            s.raw_quote_share,
            s.s_per_case,
            s.quality,
            s.note
        );
    }
    eprintln!(
        "peak footprint {:.0} MB, peak rss {:.0} MB, model file {:.0} MB, total {:.0} min",
        fp_peak as f64 / 1048576.0,
        rss_peak as f64 / 1048576.0,
        model_bytes as f64 / 1048576.0,
        t0.elapsed().as_secs_f64() / 60.0
    );
    let report = RunReport {
        who: format!("builtin:{name}"),
        bench,
        extra_mb: Some(fp_peak as f64 / 1048576.0),
        date: jiff::Timestamp::now()
            .strftime("%Y-%m-%d %H:%M UTC")
            .to_string(),
        device: std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "machdep.cpu.brand_string"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default(),
        tasks,
        cases: outcomes,
    };
    if let Some(out) = arg(&args, "--out") {
        std::fs::create_dir_all(PathBuf::from(&out).parent().unwrap()).unwrap();
        std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).unwrap();
        eprintln!("wrote {out}");
    }
    h.stop("done");
}
