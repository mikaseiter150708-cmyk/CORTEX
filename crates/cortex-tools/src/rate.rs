//! Rate limits per client (07 §2.4): token buckets of 30 calls/s with a burst of 60; `recall`,
//! `search` and `ask` additionally 10/s; `ask` 30 per minute. Over the limit → `RATE_LIMITED`
//! with `retry_after_ms`. One client never slows another.

use crate::error::ToolError;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    at: i64,
}

/// One bucket kind: capacity and refill per second.
#[derive(Debug, Clone, Copy)]
struct Rule {
    cap: f64,
    per_s: f64,
}

const ALL: Rule = Rule {
    cap: 60.0,
    per_s: 30.0,
};
const SEARCHY: Rule = Rule {
    cap: 10.0,
    per_s: 10.0,
};
const ASK: Rule = Rule {
    cap: 30.0,
    per_s: 0.5,
};

/// The buckets of every client (in memory, bounded by the number of clients).
#[derive(Debug, Default)]
pub struct Limiter {
    b: Mutex<HashMap<(String, u8), Bucket>>,
}

impl Limiter {
    fn take(&self, client: &str, kind: u8, rule: Rule, now: i64) -> Result<(), i64> {
        let mut m = self
            .b
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if m.len() > 4096 {
            m.clear();
        }
        let e = m.entry((client.to_string(), kind)).or_insert(Bucket {
            tokens: rule.cap,
            at: now,
        });
        #[allow(
            clippy::cast_precision_loss,
            reason = "milliseconds since the last call"
        )]
        let dt = (now - e.at).max(0) as f64 / 1000.0;
        e.tokens = (e.tokens + dt * rule.per_s).min(rule.cap);
        e.at = now;
        if e.tokens >= 1.0 {
            e.tokens -= 1.0;
            Ok(())
        } else {
            #[allow(clippy::cast_possible_truncation, reason = "a wait in ms")]
            let wait = ((1.0 - e.tokens) / rule.per_s * 1000.0).ceil() as i64;
            Err(wait.max(1))
        }
    }

    /// Count one call of `tool` by `client`.
    pub fn check(&self, client: &str, tool: &str, now: i64) -> Result<(), ToolError> {
        let mut r = self.take(client, 0, ALL, now);
        if r.is_ok() && matches!(tool, "recall" | "search" | "ask") {
            r = self.take(client, 1, SEARCHY, now);
        }
        if r.is_ok() && tool == "ask" {
            r = self.take(client, 2, ASK, now);
        }
        r.map_err(|wait| {
            ToolError::new("RATE_LIMITED", "too many calls")
                .details(json!({"retry_after_ms": wait}))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hundred_recalls_a_second_are_limited_for_one_client_only() {
        let l = Limiter::default();
        let mut limited = 0;
        for i in 0..100 {
            if l.check("a", "recall", 1_000 + i * 10).is_err() {
                limited += 1;
            }
        }
        assert!(limited > 50, "{limited}");
        let e = l.check("a", "recall", 2_000).unwrap_err();
        assert!(e.details["retry_after_ms"].as_i64().unwrap() > 0);
        assert!(l.check("b", "recall", 2_000).is_ok());
    }
}
