//! `usage_summary(period)` (`spec/12_pulse_dashboard.md` §7, 07 MCP): tokens, cost and the estimates
//! of a period, every figure with the table it comes from. A tool for agents: no record content,
//! only counts (class `meta`).

use super::tiles::{agent_of_step, day_start, dollars, span, tokens};
use crate::{Error, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// The periods `usage_summary` knows.
pub const PERIODS: [&str; 5] = ["today", "week", "month", "30d", "year"];

/// Start and end (exclusive) of a named period in `tz`.
pub fn bounds(period: &str, now: i64, tz: &jiff::tz::TimeZone) -> Result<(i64, i64)> {
    let s = span(now, tz)?;
    let end = now + 1;
    Ok(match period {
        "today" => (s.day, end),
        "week" => (day_start(now, tz, 6)?, end),
        "month" => (s.month, end),
        "30d" => (day_start(now, tz, 29)?, end),
        "year" => (day_start(now, tz, 364)?, end),
        other => {
            return Err(Error::Invalid(format!(
                "period must be one of {}, not {other}",
                PERIODS.join(", ")
            )))
        }
    })
}

/// Energy, water and CO₂ in the words of 12 §3: without sourced factors there is no number.
#[must_use]
pub fn estimates() -> Value {
    json!({
        "energy_wh": null, "water_ml": null, "co2_g": null,
        "status": "no reliable estimate",
        "estimate": true,
        "formula": "energy_wh = tokens_total / 1000 × factor_wh_per_1k_tokens[model_class]; water_ml = energy_wh × factor_ml_per_wh; co2_g = energy_wh × factor_g_co2_per_wh",
        "sources": "No factor file (pricing_energy.json) with a source and date per factor exists yet, and spec 12 §3 allows no number without a source; the estimates arrive in phase 6.",
    })
}

/// The summary of one period.
pub fn usage_summary(
    c: &Connection,
    period: &str,
    now: i64,
    tz: &jiff::tz::TimeZone,
) -> Result<Value> {
    let (from, to) = bounds(period, now, tz)?;
    let (tin, cached, cw, tout, usd, calls): (i64, i64, i64, i64, f64, i64) = c.query_row(
        "SELECT coalesce(sum(tokens_in), 0), coalesce(sum(tokens_cached), 0), coalesce(sum(tokens_cache_write), 0),
                coalesce(sum(tokens_out), 0), coalesce(sum(cost_usd), 0.0), count(*)
           FROM ai_usage WHERE at >= ?1 AND at < ?2",
        params![from, to],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?;
    #[allow(clippy::cast_possible_truncation, reason = "cents")]
    let cents = (usd * 100.0).round() as i64;
    let mut st = c.prepare(
        "SELECT model, sum(tokens_in + tokens_cache_write + tokens_out), sum(cost_usd), count(*) FROM ai_usage
          WHERE at >= ?1 AND at < ?2 GROUP BY model ORDER BY 2 DESC, model",
    )?;
    let by_model: Vec<Value> = st
        .query_map(params![from, to], |r| {
            let usd: f64 = r.get(2)?;
            #[allow(clippy::cast_possible_truncation, reason = "cents")]
            let cents = (usd * 100.0).round() as i64;
            Ok(json!({"model": r.get::<_, String>(0)?, "tokens": r.get::<_, i64>(1)?, "cost_cents": cents, "calls": r.get::<_, i64>(3)?}))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut st = c.prepare(
        "SELECT step, sum(cost_usd), count(*) FROM ai_usage WHERE at >= ?1 AND at < ?2 GROUP BY step",
    )?;
    let mut agents: std::collections::BTreeMap<String, (f64, i64)> =
        std::collections::BTreeMap::new();
    let mut q = st.query(params![from, to])?;
    while let Some(r) = q.next()? {
        let e = agents
            .entry(agent_of_step(&r.get::<_, String>(0)?))
            .or_default();
        e.0 += r.get::<_, f64>(1)?;
        e.1 += r.get::<_, i64>(2)?;
    }
    let by_agent: Vec<Value> = agents
        .into_iter()
        .map(|(a, (usd, n))| {
            #[allow(clippy::cast_possible_truncation, reason = "cents")]
            let cents = (usd * 100.0).round() as i64;
            json!({"agent": a, "cost_cents": cents, "calls": n})
        })
        .collect();
    let (recalls, recall_tokens): (i64, i64) = c.query_row(
        "SELECT count(*), coalesce(sum(tokens), 0) FROM recall_log WHERE created_at >= ?1 AND created_at < ?2",
        params![from, to],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let total = tin + cw + tout;
    let text = format!(
        "{period}: {} tokens ({} in, {} out), {} in {} AI call{}; {} recall{} handed over {} tokens of memory. Energy, water and CO2: no reliable estimate yet.",
        tokens(total),
        tokens(tin + cw),
        tokens(tout),
        dollars(cents),
        calls,
        if calls == 1 { "" } else { "s" },
        recalls,
        if recalls == 1 { "" } else { "s" },
        tokens(recall_tokens)
    );
    Ok(json!({
        "period": {"name": period, "from": from, "to": to, "tz": tz.iana_name().unwrap_or("UTC")},
        "tokens": {"in": tin, "cached": cached, "cache_write": cw, "out": tout, "total": total, "estimated": 0},
        "cost": {"cents": cents, "currency": "USD", "display": dollars(cents), "calls": calls},
        "by_model": by_model,
        "by_agent": by_agent,
        "recall": {"count": recalls, "tokens_handed_over": recall_tokens},
        "estimates": estimates(),
        "sources": {
            "tokens": "ai_usage: tokens_in (cached included) + tokens_cache_write + tokens_out, as the providers' usage fields reported them",
            "cost": "ai_usage.cost_usd, priced from assets/pricing.json at the time of the call, summed and rounded to the cent",
            "agents": "ai_usage.step: CORTEX's own steps, mcp_ask = MCP clients, proxy:<app> = a proxied app",
            "recall": "recall_log: recalls in the period and the tokens of memory they handed over",
            "estimates": "none: see estimates.sources",
        },
        "text": text,
    }))
}
