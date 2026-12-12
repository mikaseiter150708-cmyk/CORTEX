//! REST routes of Pulse (spec/12_pulse_dashboard.md): `GET /api/pulse` (the tiles, hero numbers
//! and ticker the page and `cortex pulse` show) and `GET /api/pulse/usage?period=` (the body of
//! the MCP tool `usage_summary`). Read-only, behind the lock guard like every record route; days
//! and months are counted in the Mac's time zone.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Query, State as AxState};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/pulse", get(pulse_route))
        .route("/api/pulse/usage", get(usage_route))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

async fn pulse_route(AxState(s): St) -> ApiResult<Json<cortex_core::pulse::Pulse>> {
    let p = blocking(move || {
        let r = s.db().reader()?;
        cortex_core::pulse::snapshot(&r, s.now(), &jiff::tz::TimeZone::system())
    })
    .await?;
    Ok(Json(p))
}

#[derive(Deserialize)]
struct UsageQuery {
    period: Option<String>,
}

async fn usage_route(AxState(s): St, Query(q): Query<UsageQuery>) -> ApiResult<Json<Value>> {
    let period = q.period.unwrap_or_else(|| "today".into());
    let v = blocking(move || {
        let r = s.db().reader()?;
        cortex_core::pulse::usage_summary(&r, &period, s.now(), &jiff::tz::TimeZone::system())
    })
    .await?;
    Ok(Json(v))
}

#[cfg(test)]
mod dev_seed {
    use cortex_core::ids::new_id;
    use cortex_core::llm::budget::{Account, Billing};
    use rusqlite::params;

    /// Fills a development record with an invented day of AI use for Pulse's screenshots and film
    /// (usage of two models, recalls with lessons, MCP tool calls), then runs the minutely aggregate:
    /// `CORTEX_PULSE_SEED_HOME=<record folder under target/> cargo test -p cortex seed_pulse_dev_record -- --ignored`.
    #[test]
    #[ignore = "writes into the record named by CORTEX_PULSE_SEED_HOME"]
    #[allow(
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "small loop counters of an invented day"
    )]
    fn seed_pulse_dev_record() {
        let Ok(home) = std::env::var("CORTEX_PULSE_SEED_HOME") else {
            return;
        };
        assert!(home.contains("/target/"), "only records under target/");
        let rec = cortex_core::Record::open(
            Some(std::path::Path::new(&home)),
            &cortex_core::keys::KeySource::File,
            &cortex_core::clock::SystemClock,
        )
        .unwrap();
        let now = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap();
        const MIN: i64 = 60_000;
        const HOUR: i64 = 60 * MIN;
        {
            let w = rec.db.writer();
            let acc = Account::create(
                &w,
                "anthropic",
                Billing::Metered,
                Some(50.0),
                now - 40 * 24 * HOUR,
            )
            .unwrap()
            .id;
            // a working day: quiet at night, busy late morning and evening
            let shape = [
                0, 0, 0, 0, 0, 0, 1, 2, 4, 7, 9, 8, 5, 6, 8, 9, 7, 5, 4, 6, 8, 7, 4, 2,
            ];
            for (h, &k) in shape.iter().enumerate() {
                for i in 0..k {
                    let at = now - (24 - h as i64) * HOUR + i64::from(i) * 5 * MIN + 7 * MIN;
                    let (model, step) = if i % 3 == 0 {
                        ("claude-haiku-4-5", "classify")
                    } else {
                        ("claude-sonnet-4-5", "lesson")
                    };
                    let tin = 180 + 37 * i64::from(i) + 11 * h as i64;
                    w.execute(
                        "INSERT INTO ai_usage(account_id, step, model, tokens_in, tokens_cached, tokens_cache_write, tokens_out, cost_usd, at)
                         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8)",
                        params![acc, step, model, tin, tin / 7, tin / 4, 0.0009 * tin as f64 / 100.0, at],
                    )
                    .unwrap();
                }
            }
            for i in 0..18_i64 {
                let id = new_id("rcl");
                let at = now - (17 - i) * 37 * MIN;
                let client = ["Claude Code", "Cursor", "Claude Code", "Codex"][(i % 4) as usize];
                w.execute(
                    "INSERT INTO recall_log(id, client, channel, tool, returned, tokens, latency_ms, created_at)
                     VALUES (?1, ?2, 'mcp', 'recall', '[]', ?3, ?4, ?5)",
                    params![id, client, 420 + 63 * i, 14 + (i * 17) % 90, at],
                )
                .unwrap();
                w.execute(
                    "INSERT INTO tool_calls(surface, tool, status, created_at) VALUES ('mcp', ?1, 'ok', ?2)",
                    params![["recall", "recall", "lessons_for", "search"][(i % 4) as usize], at],
                )
                .unwrap();
            }
        }
        cortex_core::pulse::minutely::run(&rec.db, now).unwrap();
    }
}
