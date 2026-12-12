//! The cost estimate of 05 §2.8. Before a run, each step is estimated from its units and their content
//! tokens; a run above $0.50, above 200 000 tokens or above 15 minutes waits for the owner's yes.
//!
//! ```text
//! n_calls  = ceil(units / batch_size)
//! T_in     = content_tokens · trunc + n_calls · P_fixed          P_fixed = system + schema + examples
//! T_cached = (n_calls − 1) · P_fixed · 0.9                       with provider caching, else 0
//! T_out    = n_calls · out_per_call
//! cost     = (T_in − T_cached) · p_in + T_cached · p_cached + T_out · p_out
//! duration = n_calls · latency / concurrency                     (API)
//!          = T_in / tps_in + T_out / tps_out                     (local)
//! total    = Σ steps, shown as a band of ±25 %
//! ```
//!
//! Content tokens are counted with the [`Tokens`] trait of the chunker. The starting values of the
//! table can be replaced by measured ones (`settings.memory.estimator`, [`refresh_estimator`]).

use super::mode::Mode;
use super::pricing::{tokens_f64, Price};
use crate::ids::new_id;
use crate::ingest::chunk::Tokens;
use crate::{Error, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A run above this estimated cost waits for a yes.
pub const CONFIRM_COST: f64 = 0.50;
/// A run above this many estimated tokens (in + out) waits for a yes.
pub const CONFIRM_TOKENS: u64 = 200_000;
/// A run above this estimated duration waits for a yes.
pub const CONFIRM_SECONDS: u64 = 15 * 60;
/// Half width of the shown band.
pub const BAND: f64 = 0.25;
/// Share of the fixed prompt part read from the provider's cache from the second call on.
pub const CACHE_HIT_RATE: f64 = 0.9;
/// From this many calls on a run is a backfill and the batch variant is offered (§2.7).
pub const BATCH_MIN_CALLS: u64 = 2_000;
/// Batch is the default choice when it saves at least this much.
pub const BATCH_MIN_SAVING: f64 = 2.0;
/// Parallel requests per account (§2.7, adjustable 1–16).
pub const DEFAULT_CONCURRENCY: u32 = 4;

/// Experience values of one step (table of §2.8).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StepParams {
    /// Share of the content that is sent after the step's truncation.
    pub trunc: f64,
    /// Tokens of system prompt + schema + examples, sent with every call.
    pub p_fixed: f64,
    /// Output tokens per call.
    pub out_per_call: f64,
    /// Seconds per call over an API.
    pub latency_s: f64,
}

/// Starting values of §2.8.
#[must_use]
pub fn default_params(step: &str) -> Option<StepParams> {
    let (trunc, p_fixed, out_per_call, latency_s) = match step {
        "classify" => (0.85, 1_400.0, 1_400.0, 6.0),
        "extract_conv" => (1.0, 2_200.0, 900.0, 20.0),
        "detect_lessons" => (1.0, 2_600.0, 350.0, 9.0),
        "extract_prefs_decisions" => (0.4, 1_800.0, 250.0, 8.0),
        "extract_directions" => (0.4, 1_700.0, 220.0, 8.0),
        "write_notes" => (1.0, 2_000.0, 1_300.0, 35.0),
        _ => return None,
    };
    Some(StepParams {
        trunc,
        p_fixed,
        out_per_call,
        latency_s,
    })
}

/// What is known about one step of a planned run.
#[derive(Debug, Clone, PartialEq)]
pub struct StepInput {
    /// Step.
    pub step: String,
    /// Units (records, windows, moments, conversations, note targets).
    pub units: u64,
    /// Content tokens of all units together, before the step's truncation.
    pub content_tokens: u64,
    /// Units per call.
    pub batch_size: u32,
    /// Experience values.
    pub params: StepParams,
    /// Price of the model this step runs on.
    pub price: Price,
    /// The provider caches the fixed prompt part.
    pub caching: bool,
}

impl StepInput {
    /// A step of the §2.8 table with its starting values and the batch size of §2.7 for `mode`.
    pub fn of(
        step: &str,
        mode: Mode,
        units: u64,
        content_tokens: u64,
        price: Price,
        caching: bool,
    ) -> Result<Self> {
        let params = default_params(step)
            .ok_or_else(|| Error::Invalid(format!("no estimate values for step {step}")))?;
        let batch_size = super::steps::limits(step).map_or(1, |l| l.batch(mode).max(1));
        Ok(Self {
            step: step.to_string(),
            units,
            content_tokens,
            batch_size,
            params,
            price,
            caching,
        })
    }
}

/// Sum of the tokens of several texts, counted the way the chunker counts.
#[must_use]
pub fn count_tokens<'a, I: IntoIterator<Item = &'a str>>(texts: I, tok: &dyn Tokens) -> u64 {
    texts
        .into_iter()
        .map(|t| u64::try_from(tok.count(t)).unwrap_or(u64::MAX))
        .sum()
}

/// How fast calls go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Speed {
    /// Over an API with this many parallel requests.
    Api {
        /// Parallel requests.
        concurrency: u32,
    },
    /// A local model with the measured throughput of `settings.memory.local_bench`.
    Local {
        /// Prompt tokens per second.
        tps_in: f64,
        /// Generated tokens per second.
        tps_out: f64,
    },
    /// A local model that was never measured: the duration is unknown.
    Unmeasured,
}

impl Speed {
    /// The local speed from `settings.memory.local_bench` (`{"tps_in": …, "tps_out": …}`).
    pub fn local_from_settings(conn: &Connection) -> Result<Self> {
        let v = crate::db::get_setting(conn, "memory.local_bench")?;
        let get = |k: &str| {
            v.as_ref()
                .and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0)
        };
        Ok(match (get("tps_in"), get("tps_out")) {
            (Some(tps_in), Some(tps_out)) => Self::Local { tps_in, tps_out },
            _ => Self::Unmeasured,
        })
    }
}

/// The estimate of one step.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepEstimate {
    /// Step.
    pub step: String,
    /// Units.
    pub units: u64,
    /// Calls.
    pub calls: u64,
    /// Input tokens.
    pub tokens_in: u64,
    /// Of those from the provider's cache.
    pub tokens_cached: u64,
    /// Output tokens.
    pub tokens_out: u64,
    /// Cost.
    pub cost: f64,
    /// Seconds; `None` when the speed is unknown.
    pub duration_s: Option<u64>,
}

/// Why an estimate needs the owner's yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// More than $0.50.
    Cost,
    /// More than 200 000 tokens.
    Tokens,
    /// More than 15 minutes.
    Duration,
    /// The duration cannot be estimated (local model never measured).
    DurationUnknown,
}

/// The cheaper, slower variant over a batch API.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BatchOption {
    /// Cost over the batch API (half).
    pub cost: f64,
    /// What it saves.
    pub saving: f64,
    /// It can take up to this many hours.
    pub max_hours: u32,
    /// Preselected (saving of at least $2).
    pub default: bool,
}

/// What a dialog shows before a run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    /// Mode of the run.
    pub mode: Mode,
    /// Per step.
    pub steps: Vec<StepEstimate>,
    /// Calls in total.
    pub calls: u64,
    /// Input tokens in total.
    pub tokens_in: u64,
    /// Output tokens in total.
    pub tokens_out: u64,
    /// Expected cost.
    pub cost: f64,
    /// Lower end of the band (−25 %).
    pub cost_low: f64,
    /// Upper end of the band (+25 %).
    pub cost_high: f64,
    /// Seconds in total; `None` when unknown.
    pub duration_s: Option<u64>,
    /// Batch variant, when the run is a backfill and the provider has a batch API.
    pub batch: Option<BatchOption>,
    /// Why the run waits for a yes; empty: it may run without asking (it still counts in the budget).
    pub reasons: Vec<Reason>,
}

impl Estimate {
    /// Does the run wait for the owner's yes?
    #[must_use]
    pub fn needs_confirmation(&self) -> bool {
        !self.reasons.is_empty()
    }

    /// One line for the dialog: `$77–$129 · ~3 h 10 min` (`batch ≤ 24 h ~$52` appended when offered).
    #[must_use]
    pub fn headline(&self) -> String {
        let mut s = format!("${:.0}\u{2013}${:.0}", self.cost_low, self.cost_high);
        if self.cost_high < 10.0 {
            s = format!("${:.2}\u{2013}${:.2}", self.cost_low, self.cost_high);
        }
        // writing to a String cannot fail
        let _ = match self.duration_s {
            Some(d) if d >= 3600 => {
                write!(s, " \u{b7} ~{} h {} min", d / 3600, d % 3600 / 60)
            }
            Some(d) => write!(s, " \u{b7} ~{} min", d.div_ceil(60)),
            None => write!(s, " \u{b7} duration unknown"),
        };
        if let Some(b) = &self.batch {
            let _ = write!(
                s,
                " \u{b7} batch \u{2264} {} h ~${:.0}",
                b.max_hours, b.cost
            );
        }
        s
    }
}

fn round_u64(x: f64) -> u64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "non-negative and far below 2^63"
    )]
    let n = x.max(0.0).round() as u64;
    n
}

/// Estimate one step.
#[must_use]
pub fn estimate_step(input: &StepInput, speed: Speed) -> StepEstimate {
    let batch = u64::from(input.batch_size.max(1));
    let calls = input.units.div_ceil(batch);
    let n = tokens_f64(calls);
    let p = input.params;
    let t_in = tokens_f64(input.content_tokens) * p.trunc + n * p.p_fixed;
    let t_cached = if input.caching && calls > 0 {
        (n - 1.0) * p.p_fixed * CACHE_HIT_RATE
    } else {
        0.0
    };
    let t_out = n * p.out_per_call;
    let cost = (t_in - t_cached) * input.price.p_in
        + t_cached * input.price.p_cached
        + t_out * input.price.p_out;
    let duration_s = match speed {
        Speed::Api { concurrency } => {
            Some(round_u64(n * p.latency_s / f64::from(concurrency.max(1))))
        }
        Speed::Local { tps_in, tps_out } => Some(round_u64(t_in / tps_in + t_out / tps_out)),
        Speed::Unmeasured => None,
    };
    StepEstimate {
        step: input.step.clone(),
        units: input.units,
        calls,
        tokens_in: round_u64(t_in),
        tokens_cached: round_u64(t_cached),
        tokens_out: round_u64(t_out),
        cost,
        duration_s,
    }
}

/// Estimate a run of several steps. `batch_api`: the provider has an asynchronous batch API.
#[must_use]
pub fn estimate(mode: Mode, inputs: &[StepInput], speed: Speed, batch_api: bool) -> Estimate {
    let steps: Vec<StepEstimate> = inputs.iter().map(|i| estimate_step(i, speed)).collect();
    let calls = steps.iter().map(|s| s.calls).sum();
    let tokens_in: u64 = steps.iter().map(|s| s.tokens_in).sum();
    let tokens_out: u64 = steps.iter().map(|s| s.tokens_out).sum();
    let cost: f64 = steps.iter().map(|s| s.cost).sum();
    let duration_s = steps.iter().map(|s| s.duration_s).sum::<Option<u64>>();
    let mut reasons = Vec::new();
    if cost > CONFIRM_COST {
        reasons.push(Reason::Cost);
    }
    if tokens_in + tokens_out > CONFIRM_TOKENS {
        reasons.push(Reason::Tokens);
    }
    match duration_s {
        Some(d) if d > CONFIRM_SECONDS => reasons.push(Reason::Duration),
        None if calls > 0 => reasons.push(Reason::DurationUnknown),
        _ => {}
    }
    let batch = (batch_api && calls > BATCH_MIN_CALLS).then(|| {
        let saving = cost * 0.5;
        BatchOption {
            cost: cost - saving,
            saving,
            max_hours: 24,
            default: saving >= BATCH_MIN_SAVING,
        }
    });
    Estimate {
        mode,
        steps,
        calls,
        tokens_in,
        tokens_out,
        cost,
        cost_low: cost * (1.0 - BAND),
        cost_high: cost * (1.0 + BAND),
        duration_s,
        batch,
        reasons,
    }
}

/// A run was refused because it is large and nobody said yes yet. Carries what to show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NeedsConfirmation {
    /// Id of the stored estimate (`run_estimates.id`).
    pub estimate_id: String,
    /// The estimate.
    pub estimate: Estimate,
}

/// Permission to start a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ticket {
    /// Id of the stored estimate; `None` for a small run that needs no yes.
    pub estimate_id: Option<String>,
}

fn as_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Ask to start a run. A small run gets its ticket at once. A run above a threshold is stored in
/// `run_estimates` and refused with the estimate, unless `confirmed` is set (the yes of the dialog, CLI
/// `--yes`); then it is stored as approved.
pub fn authorize(
    conn: &Connection,
    estimate: &Estimate,
    scope: &serde_json::Value,
    confirmed: bool,
    now_ms: i64,
) -> Result<std::result::Result<Ticket, NeedsConfirmation>> {
    if !estimate.needs_confirmation() {
        return Ok(Ok(Ticket { estimate_id: None }));
    }
    let id = new_id("est");
    conn.execute(
        "INSERT INTO run_estimates(id, scope, steps, tokens_in, tokens_out, cost_low, cost_high, duration_s, \
         batch_option, status, created_at, decided_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            scope.to_string(),
            serde_json::to_string(&estimate.steps)?,
            as_i64(estimate.tokens_in),
            as_i64(estimate.tokens_out),
            estimate.cost_low,
            estimate.cost_high,
            estimate.duration_s.map(as_i64),
            estimate.batch.as_ref().map(serde_json::to_string).transpose()?,
            if confirmed { "approved" } else { "pending" },
            now_ms,
            confirmed.then_some(now_ms),
        ],
    )?;
    Ok(if confirmed {
        Ok(Ticket {
            estimate_id: Some(id),
        })
    } else {
        Err(NeedsConfirmation {
            estimate_id: id,
            estimate: estimate.clone(),
        })
    })
}

/// The owner's answer to a stored estimate. Returns the ticket on yes.
pub fn decide(
    conn: &Connection,
    estimate_id: &str,
    yes: bool,
    now_ms: i64,
) -> Result<Option<Ticket>> {
    let n = conn.execute(
        "UPDATE run_estimates SET status = ?2, decided_at = ?3 WHERE id = ?1 AND status = 'pending'",
        params![estimate_id, if yes { "approved" } else { "declined" }, now_ms],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("pending estimate {estimate_id}")));
    }
    Ok(yes.then(|| Ticket {
        estimate_id: Some(estimate_id.to_string()),
    }))
}

/// Experience values per step with the measured ones from `settings.memory.estimator` laid over the
/// starting values.
pub fn params_from_settings(conn: &Connection, step: &str) -> Result<Option<StepParams>> {
    let Some(mut p) = default_params(step) else {
        return Ok(None);
    };
    if let Some(v) = crate::db::get_setting(conn, "memory.estimator")? {
        let get = |k: &str| {
            v.get(step)
                .and_then(|s| s.get(k))
                .and_then(serde_json::Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0)
        };
        if let Some(x) = get("out_per_call") {
            p.out_per_call = x;
        }
        if let Some(x) = get("latency_s") {
            p.latency_s = x;
        }
    }
    Ok(Some(p))
}

/// Recompute the measured values from the last `window` calls of every step in `ai_usage` (mean output
/// tokens and mean duration per call) and store them in `settings.memory.estimator`.
pub fn refresh_estimator(conn: &Connection, window: u32, now_ms: i64) -> Result<()> {
    let steps: Vec<String> = {
        let mut st = conn.prepare("SELECT DISTINCT step FROM ai_usage ORDER BY step")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut out: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    for step in steps {
        let (n, avg_out, avg_ms): (i64, Option<f64>, Option<f64>) = conn.query_row(
            "SELECT count(*), avg(tokens_out), avg(nullif(duration_ms, 0)) FROM \
             (SELECT tokens_out, duration_ms FROM ai_usage WHERE step = ?1 ORDER BY id DESC LIMIT ?2)",
            params![step, window],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if n == 0 {
            continue;
        }
        let mut entry = serde_json::Map::new();
        entry.insert("calls".into(), n.into());
        if let Some(x) = avg_out {
            entry.insert("out_per_call".into(), x.into());
        }
        if let Some(x) = avg_ms {
            entry.insert("latency_s".into(), (x / 1000.0).into());
        }
        out.insert(step, serde_json::Value::Object(entry));
    }
    crate::db::set_setting(
        conn,
        "memory.estimator",
        &serde_json::to_value(out)?,
        now_ms,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // the invented price list of the spec example: light $1/$5 per million, cached $0.10;
    // extract $3/$15, cached $0.30
    fn light() -> Price {
        Price::per_million(1.0, 5.0, Some(0.10), None)
    }
    fn extract() -> Price {
        Price::per_million(3.0, 15.0, Some(0.30), None)
    }
    const API: Speed = Speed::Api { concurrency: 4 };

    #[test]
    fn classify_example_of_the_spec_by_hand() {
        // 30 000 records of 180 tokens, batches of 40
        let i = StepInput::of("classify", Mode::Api, 30_000, 30_000 * 180, light(), true).unwrap();
        assert_eq!(i.batch_size, 40);
        let e = estimate_step(&i, API);
        assert_eq!(e.calls, 750);
        // T_in = 30 000·180·0.85 + 750·1 400 = 4 590 000 + 1 050 000
        assert_eq!(e.tokens_in, 5_640_000);
        // cached = 749·1 400·0.9
        assert_eq!(e.tokens_cached, 943_740);
        assert_eq!(e.tokens_out, 1_050_000);
        // (5 640 000 − 943 740)·1 + 943 740·0.10 + 1 050 000·5 = 4 696 260 + 94 374 + 5 250 000 µ$
        assert!((e.cost - 10.040_634).abs() < 1e-9, "{}", e.cost);
        // 750 calls · 6 s / 4 in parallel
        assert_eq!(e.duration_s, Some(1125));
    }

    #[test]
    fn extract_example_and_totals() {
        // 9 M content tokens in 1 650 windows
        let x =
            StepInput::of("extract_conv", Mode::Api, 1_650, 9_000_000, extract(), true).unwrap();
        let e = estimate_step(&x, API);
        assert_eq!(
            (e.calls, e.tokens_in, e.tokens_cached, e.tokens_out),
            (1_650, 12_630_000, 3_265_020, 1_485_000)
        );
        // (12 630 000 − 3 265 020)·3 + 3 265 020·0.3 + 1 485 000·15 = 28 094 940 + 979 506 + 22 275 000 µ$
        assert!((e.cost - 51.349_446).abs() < 1e-9, "{}", e.cost);
        let c = StepInput::of("classify", Mode::Api, 30_000, 5_400_000, light(), true).unwrap();
        let total = estimate(Mode::Api, &[c, x], API, true);
        assert_eq!(total.calls, 2_400);
        assert!((total.cost - 61.390_08).abs() < 1e-9);
        assert!((total.cost_low - total.cost * 0.75).abs() < 1e-9);
        assert!((total.cost_high - total.cost * 1.25).abs() < 1e-9);
        assert_eq!(total.duration_s, Some(1125 + 8250));
        assert_eq!(
            total.reasons,
            [Reason::Cost, Reason::Tokens, Reason::Duration]
        );
        let b = total.batch.clone().unwrap();
        assert!((b.cost - total.cost / 2.0).abs() < 1e-9 && b.default && b.max_hours == 24);
        assert_eq!(
            total.headline(),
            "$46\u{2013}$77 \u{b7} ~2 h 36 min \u{b7} batch \u{2264} 24 h ~$31"
        );
        // no batch API, or not a backfill: no batch variant
        let c = StepInput::of("classify", Mode::Api, 30_000, 5_400_000, light(), true).unwrap();
        assert!(estimate(Mode::Api, std::slice::from_ref(&c), API, true)
            .batch
            .is_none());
        assert!(estimate(Mode::Api, &[c], API, false).batch.is_none());
    }

    #[test]
    fn thresholds_each_on_its_own() {
        let step = |units: u64, content: u64, price: Price, params: StepParams| StepInput {
            step: "x".into(),
            units,
            content_tokens: content,
            batch_size: 1,
            params,
            price,
            caching: false,
        };
        let p = StepParams {
            trunc: 1.0,
            p_fixed: 0.0,
            out_per_call: 0.0,
            latency_s: 1.0,
        };
        // small live run: no question
        let e = estimate(Mode::Api, &[step(3, 9_000, light(), p)], API, true);
        assert!(!e.needs_confirmation() && e.batch.is_none());
        assert!((e.cost - 0.009).abs() < 1e-12);
        // exactly at a limit is still small; one above is not
        let e = estimate(Mode::Api, &[step(1, 200_000, Price::FREE, p)], API, false);
        assert!(e.reasons.is_empty(), "{:?}", e.reasons);
        let e = estimate(Mode::Api, &[step(1, 200_001, Price::FREE, p)], API, false);
        assert_eq!(e.reasons, [Reason::Tokens]);
        let e = estimate(
            Mode::Api,
            &[step(
                1,
                100_000,
                Price::per_million(5.01, 0.0, None, None),
                p,
            )],
            API,
            false,
        );
        assert_eq!(e.reasons, [Reason::Cost]);
        let slow = StepParams {
            latency_s: 4.0,
            ..p
        };
        let e = estimate(
            Mode::Api,
            &[step(901, 0, Price::FREE, slow)],
            Speed::Api { concurrency: 4 },
            false,
        );
        assert_eq!(
            (e.duration_s, e.reasons.clone()),
            (Some(901), vec![Reason::Duration])
        );
        let e = estimate(
            Mode::Api,
            &[step(900, 0, Price::FREE, slow)],
            Speed::Api { concurrency: 4 },
            false,
        );
        assert!(e.reasons.is_empty(), "{:?}", e.reasons);
    }

    #[test]
    fn local_duration_from_measured_throughput() {
        let i = StepInput::of(
            "detect_lessons",
            Mode::Local,
            10,
            38_000,
            Price::FREE,
            false,
        )
        .unwrap();
        // T_in = 38 000 + 10·2 600 = 64 000; T_out = 3 500
        let e = estimate(
            Mode::Local,
            std::slice::from_ref(&i),
            Speed::Local {
                tps_in: 400.0,
                tps_out: 25.0,
            },
            false,
        );
        assert_eq!((e.tokens_in, e.tokens_out, e.cost), (64_000, 3_500, 0.0));
        // 64 000/400 + 3 500/25 = 160 + 140
        assert_eq!(e.duration_s, Some(300));
        assert!(e.reasons.is_empty(), "{:?}", e.reasons);
        // never measured: the duration is unknown, so the run asks
        let e = estimate(Mode::Local, &[i], Speed::Unmeasured, false);
        assert_eq!(
            (e.duration_s, e.reasons.clone()),
            (None, vec![Reason::DurationUnknown])
        );
        assert!(e.headline().ends_with("duration unknown"));
    }

    #[test]
    fn tokens_are_counted_with_the_chunkers_trait() {
        struct Words;
        impl Tokens for Words {
            fn count(&self, text: &str) -> usize {
                text.split_whitespace().count()
            }
        }
        assert_eq!(count_tokens(["one two three", "four", ""], &Words), 4);
        assert!(StepInput::of("embed", Mode::Api, 1, 1, Price::FREE, false).is_err());
        // local batch size of §2.7
        assert_eq!(
            StepInput::of("classify", Mode::Local, 1, 1, Price::FREE, false)
                .unwrap()
                .batch_size,
            15
        );
    }
}
