//! `cortex-llm`, the helper process of the built-in AI (spec 22 §4).
//!
//! The service starts it when a job needs the model and hands it one end of a Unix socket pair as
//! its standard input. It then:
//! 1. enters a sandbox without any network right (macOS `sandbox_init`, spec 22 §4 and test 3);
//! 2. watches memory pressure and ends at `warn` or higher at once (spec 22 §4, §5);
//! 3. loads the model (`mmap`, Metal) and says `ready`;
//! 4. answers one request at a time (parallelism 1) and ends 60 s after the last one, when the
//!    service closes the socket, or on `shutdown`.
//!
//! It writes no log, no prompt and no answer anywhere but the socket (spec 22 §7): llama.cpp's own
//! logging is switched off, and its standard error goes to /dev/null (the service opens it so).
#![allow(
    clippy::print_stderr,
    reason = "only fixed usage lines before the sandbox, never prompt text"
)]

#[path = "ffi/engine.rs"]
mod engine;
#[path = "ffi/sandbox.rs"]
mod sandbox;

use cortex_llm::proto::{self, Reply, Request, StopReason, Turn};
use engine::Engine;
use std::io::{BufRead, ErrorKind, Write};
use std::time::{Duration, Instant};

/// Start options (argv).
#[derive(Debug, Default)]
struct Opts {
    model: String,
    n_ctx: u32,
    template: String,
    assistant_prefix: String,
    kv_q8: bool,
    /// Tokens per decode step of the prompt (the compute buffers grow with it).
    batch: u32,
    idle_s: u64,
    test_engine: bool,
    /// Measuring runs of the catalogue only (`examples/builtin_eval.rs`): keep running at pressure
    /// `warn`. The service never passes it.
    no_pressure_exit: bool,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        n_ctx: 8192,
        batch: 512,
        template: "chatml".into(),
        idle_s: proto::IDLE_EXIT_S,
        ..Opts::default()
    };
    let mut i = 1;
    while i < args.len() {
        let next = |i: usize| args.get(i + 1).cloned().ok_or("missing value");
        match args[i].as_str() {
            "--model" => o.model = next(i)?,
            "--ctx" => o.n_ctx = next(i)?.parse().map_err(|_| "bad --ctx")?,
            "--batch" => o.batch = next(i)?.parse().map_err(|_| "bad --batch")?,
            "--template" => o.template = next(i)?,
            "--assistant-prefix" => o.assistant_prefix = next(i)?,
            "--kv-q8" => {
                o.kv_q8 = true;
                i += 1;
                continue;
            }
            "--no-pressure-exit" => {
                o.no_pressure_exit = true;
                i += 1;
                continue;
            }
            "--idle-secs" => o.idle_s = next(i)?.parse().map_err(|_| "bad --idle-secs")?,
            // a scripted stand-in for the life-cycle tests; debug builds only
            "--test-engine" if cfg!(debug_assertions) => {
                o.test_engine = true;
                i += 1;
                continue;
            }
            _ => return Err("unknown argument".into()),
        }
        i += 2;
    }
    if o.model.is_empty() && !o.test_engine {
        return Err("--model is required".into());
    }
    Ok(o)
}

fn send(out: &mut dyn Write, r: &Reply) -> bool {
    out.write_all(proto::line(r).as_bytes()).is_ok()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opts = match parse(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("cortex-llm: {e}");
            std::process::exit(2);
        }
    };
    // the network goes before anything else is read
    if !sandbox::deny_network() {
        std::process::exit(3);
    }
    if !opts.no_pressure_exit {
        sandbox::watch_pressure();
    }
    // the Mac: one end of a socket pair as standard input; Windows: standard input and output
    // (two anonymous pipes of the service, D-104)
    #[cfg(unix)]
    {
        let Some(sock) = sandbox::socket() else {
            std::process::exit(4);
        };
        let Ok(mut out) = sock.try_clone() else {
            return;
        };
        // reads wake every 500 ms, so the idle end is seen without a request
        let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
        run(&opts, std::io::BufReader::new(sock), &mut out);
    }
    #[cfg(windows)]
    {
        run(&opts, std::io::stdin().lock(), &mut std::io::stdout());
    }
}

fn run(opts: &Opts, mut reader: impl BufRead, out: &mut dyn Write) {
    let t0 = Instant::now();
    let loaded = if opts.test_engine {
        Ok(engine::boxed_test())
    } else {
        engine::load(&opts.model, opts.n_ctx, opts.kv_q8, opts.batch)
    };
    let mut eng: Box<dyn Engine> = match loaded {
        Ok(e) => e,
        Err(code) => {
            send(out, &Reply::Error { id: None, code });
            return;
        }
    };
    let info = eng.info();
    if !send(
        out,
        &Reply::Ready {
            n_ctx: info.n_ctx,
            model_bytes: info.model_bytes,
            params: info.params,
            load_ms: u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX),
        },
    ) {
        return;
    }
    let mut last = Instant::now();
    let mut buf = String::new();
    loop {
        if last.elapsed() >= Duration::from_secs(opts.idle_s) {
            return;
        }
        match reader.read_line(&mut buf) {
            Ok(0) => return, // the service went away
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(_) => return,
        }
        let line = std::mem::take(&mut buf);
        let Ok(req) = serde_json::from_str::<Request>(line.trim()) else {
            send(
                out,
                &Reply::Error {
                    id: None,
                    code: "bad_request".into(),
                },
            );
            continue;
        };
        let keep = handle(opts, eng.as_mut(), out, req);
        last = Instant::now();
        if !keep {
            return;
        }
    }
}

fn handle(opts: &Opts, eng: &mut dyn Engine, out: &mut dyn Write, req: Request) -> bool {
    match req {
        Request::Shutdown => false,
        Request::Count { id, text } => send(
            out,
            &Reply::Counted {
                id,
                tokens: eng.count(&text),
            },
        ),
        Request::ProbeNetwork { id, port } => {
            if cfg!(debug_assertions) {
                let (blocked, errno) = sandbox::probe_tcp(port);
                send(out, &Reply::Probe { id, blocked, errno })
            } else {
                send(
                    out,
                    &Reply::Error {
                        id: Some(id),
                        code: "unknown_op".into(),
                    },
                )
            }
        }
        Request::Complete {
            id,
            system,
            messages,
            max_tokens,
            temperature,
            grammar,
            stream,
        } => {
            let t = Instant::now();
            let mut turns = Vec::with_capacity(messages.len() + 1);
            turns.push(Turn {
                role: "system".into(),
                content: system,
            });
            turns.extend(messages);
            let Some(mut prompt) = eng.template(&opts.template, &turns) else {
                return send(
                    out,
                    &Reply::Error {
                        id: Some(id),
                        code: "bad_template".into(),
                    },
                );
            };
            prompt.push_str(&opts.assistant_prefix);
            let mut pending: Vec<u8> = Vec::new();
            let mut alive = true;
            let mut on_piece = |bytes: &[u8]| -> bool {
                if !stream {
                    return true;
                }
                pending.extend_from_slice(bytes);
                // send whole characters only
                let cut = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(e) => e.valid_up_to(),
                };
                if cut > 0 {
                    let delta = String::from_utf8_lossy(&pending[..cut]).into_owned();
                    pending.drain(..cut);
                    alive = send(out, &Reply::Delta { id, delta });
                }
                alive
            };
            let r = eng.generate(
                &prompt,
                grammar.as_deref(),
                max_tokens,
                temperature,
                &mut on_piece,
            );
            match r {
                Ok(g) => send(
                    out,
                    &Reply::Done {
                        id,
                        text: g.text,
                        tokens_in: g.tokens_in,
                        tokens_out: g.tokens_out,
                        stop: if g.max_tokens {
                            StopReason::MaxTokens
                        } else {
                            StopReason::End
                        },
                        ms: u64::try_from(t.elapsed().as_millis()).unwrap_or(u64::MAX),
                    },
                ),
                Err(code) => send(out, &Reply::Error { id: Some(id), code }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn a(v: &[&str]) -> Vec<String> {
        std::iter::once("cortex-llm")
            .chain(v.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn arguments() {
        let o = parse(&a(&["--model", "/m.gguf", "--ctx", "16384", "--kv-q8"])).unwrap();
        assert_eq!(
            (o.model.as_str(), o.n_ctx, o.kv_q8),
            ("/m.gguf", 16384, true)
        );
        assert_eq!(o.idle_s, 60);
        assert!(parse(&a(&[])).is_err());
        assert!(parse(&a(&["--model"])).is_err());
        assert!(parse(&a(&["--model", "x", "--listen", "0.0.0.0:80"])).is_err());
        assert!(parse(&a(&["--test-engine"])).unwrap().test_engine);
    }
}
