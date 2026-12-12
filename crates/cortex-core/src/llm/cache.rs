//! The LLM cache (05 §3.5, §0.3): `llm_cache(key, step, model, response_json, created_at)` with
//! `key = sha256(step ‖ prompt_version ‖ schema_version ‖ model ‖ input_hash)`. A hit is not paid again.
//! A new model or a new prompt changes the key, so old entries are simply no longer hit. "Forget"
//! removes every entry whose input held a forgotten record (`llm_cache_inputs(key, record_id)`).
//!
//! Only answers that passed validation are stored, as they came from the model: with handles and
//! placeholders, never with names put back.

use super::provider::LlmRequest;
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn feed(h: &mut Sha256, part: &[u8]) {
    // length first, so no two different lists of parts hash alike
    h.update(u64::try_from(part.len()).unwrap_or(u64::MAX).to_be_bytes());
    h.update(part);
}

/// Hash of everything that goes to the model: system prompt, every turn, the output limit, the
/// temperature and the schema.
#[must_use]
pub fn input_hash(req: &LlmRequest) -> [u8; 32] {
    let mut h = Sha256::new();
    feed(&mut h, req.system.as_bytes());
    for m in &req.messages {
        feed(&mut h, m.role.as_str().as_bytes());
        feed(&mut h, m.content.as_bytes());
    }
    feed(&mut h, &req.max_tokens.to_be_bytes());
    feed(&mut h, &req.temperature.to_be_bytes());
    let schema = req
        .schema
        .as_ref()
        .map(Value::to_string)
        .unwrap_or_default();
    feed(&mut h, schema.as_bytes());
    h.finalize().into()
}

/// The idempotency key of a call.
#[must_use]
pub fn key(
    step: &str,
    prompt_version: &str,
    schema_version: &str,
    model: &str,
    input_hash: &[u8; 32],
) -> [u8; 32] {
    let mut h = Sha256::new();
    for part in [step, prompt_version, schema_version, model] {
        feed(&mut h, part.as_bytes());
    }
    feed(&mut h, input_hash);
    h.finalize().into()
}

/// The cached answer for a key.
pub fn get(conn: &Connection, key: &[u8; 32]) -> Result<Option<Value>> {
    let text: Option<String> = conn
        .query_row(
            "SELECT response_json FROM llm_cache WHERE key = ?1",
            [key.as_slice()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match text {
        Some(t) => Some(serde_json::from_str(&t)?),
        None => None,
    })
}

/// Store a validated answer with the records its input held.
pub fn put(
    conn: &Connection,
    key: &[u8; 32],
    step: &str,
    model: &str,
    response: &Value,
    record_ids: &[String],
    now_ms: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO llm_cache(key, step, model, response_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(key) DO UPDATE SET response_json = excluded.response_json, created_at = excluded.created_at",
        params![key.as_slice(), step, model, response.to_string(), now_ms],
    )?;
    for id in record_ids {
        // material that is not a stored record has no row to point at
        conn.execute(
            "INSERT OR IGNORE INTO llm_cache_inputs(key, record_id) SELECT ?1, id FROM records WHERE id = ?2",
            params![key.as_slice(), id],
        )?;
    }
    Ok(())
}

/// Forget: delete every cached answer whose input held this record. Returns how many went.
pub fn forget_record(conn: &Connection, record_id: &str) -> Result<usize> {
    let n = conn.execute(
        "DELETE FROM llm_cache WHERE key IN (SELECT key FROM llm_cache_inputs WHERE record_id = ?1)",
        [record_id],
    )?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::super::provider::test_request;
    use super::*;
    use serde_json::json;

    #[test]
    fn key_changes_with_every_part() {
        let h = input_hash(&test_request(None));
        let base = key("classify", "classify.v2", "classify.v2", "model-a", &h);
        assert_eq!(
            base,
            key("classify", "classify.v2", "classify.v2", "model-a", &h)
        );
        let others = [
            key("extract_conv", "classify.v2", "classify.v2", "model-a", &h),
            key("classify", "classify.v3", "classify.v2", "model-a", &h),
            key("classify", "classify.v2", "classify.v3", "model-a", &h),
            key("classify", "classify.v2", "classify.v2", "model-b", &h),
            key(
                "classify",
                "classify.v2",
                "classify.v2",
                "model-a",
                &input_hash(&test_request(Some(json!({})))),
            ),
            // parts do not run into each other
            key("classif", "yclassify.v2", "classify.v2", "model-a", &h),
        ];
        for o in others {
            assert_ne!(base, o);
        }
        let mut other_text = test_request(None);
        other_text.messages[0].content.push('!');
        assert_ne!(h, input_hash(&other_text));
        let mut other_limit = test_request(None);
        other_limit.max_tokens += 1;
        assert_ne!(h, input_hash(&other_limit));
    }
}
