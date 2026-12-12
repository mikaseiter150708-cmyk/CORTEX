//! Demo corpus (`demo/out/corpus.ndjson`, D-008) into a record: same pipeline, same seals.
//! Used by `cortex demo corpus install`, the e2e tests and the phase acceptance measurements.

use super::{store_batch, Capture, NormConversation, NormMessage, Stats};
use crate::clock::Clock;
use crate::db::Db;
use crate::error::Result;
use crate::ledger::Ledger;
use crate::record;
use serde_json::Value;
use std::collections::HashMap;
use std::io::BufRead;

const KNOWN: &[&str] = &[
    "claude_code",
    "codex_cli",
    "chatgpt_export",
    "claude_export",
    "gemini_takeout",
    "markdown_vault",
    "apple_notes",
    "whatsapp",
    "kindle",
    "voice_memos",
    "quick_capture",
];

fn author(speaker: &str) -> &'static str {
    match speaker {
        "user" => "human",
        "other" => "quoted",
        _ => "machine",
    }
}

/// Import up to `limit` records of the corpus. Returns the counters.
#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "one streaming pass over the corpus"
)]
pub fn install(db: &Db, clock: &dyn Clock, path: &std::path::Path, limit: usize) -> Result<Stats> {
    let f = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut projects: HashMap<String, String> = HashMap::new();
    let mut convs: HashMap<String, (String, NormConversation)> = HashMap::new();
    let mut pending: Vec<(String, NormMessage)> = Vec::new();
    let mut total = Stats::default();
    let mut seen = 0usize;
    let flush = |pending: &mut Vec<(String, NormMessage)>,
                 convs: &HashMap<String, (String, NormConversation)>,
                 total: &mut Stats|
     -> Result<()> {
        if pending.is_empty() {
            return Ok(());
        }
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ledger = Ledger::load(&tx, clock)?;
        let mut i = 0;
        while i < pending.len() {
            let conv = pending[i].0.clone();
            let j = pending[i..]
                .iter()
                .position(|(c, _)| *c != conv)
                .map_or(pending.len(), |p| i + p);
            let msgs: Vec<NormMessage> = pending[i..j].iter().map(|(_, m)| m.clone()).collect();
            if let Some((kind, nc)) = convs.get(&conv) {
                let src = record::ensure_source(
                    &tx,
                    kind,
                    &format!("Demo · {kind}"),
                    Some(&format!("demo:{kind}")),
                    clock.now_ms(),
                )?;
                let s = store_batch(&tx, &ledger, &src, kind, kind, nc, &msgs, Capture::Import)?;
                total.add(&s);
            }
            i = j;
        }
        tx.commit()?;
        pending.clear();
        Ok(())
    };
    for line in f.lines() {
        let line = line?;
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match v.get("$type").and_then(Value::as_str) {
            Some("project") => {
                if let (Some(k), Some(p)) = (
                    v.get("key").and_then(Value::as_str),
                    v.get("path").and_then(Value::as_str),
                ) {
                    projects.insert(k.to_string(), p.to_string());
                }
            }
            Some("conversation") => {
                let id = v
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let src = v
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("quick_capture");
                let kind = if KNOWN.contains(&src) {
                    src
                } else {
                    "quick_capture"
                };
                let nc = NormConversation {
                    external_id: id.clone(),
                    title: v.get("title").and_then(Value::as_str).map(str::to_string),
                    project_path: v
                        .get("project")
                        .and_then(Value::as_str)
                        .and_then(|p| projects.get(p).cloned()),
                    meta: serde_json::json!({"demo": true, "space": v.get("space")}),
                    ..NormConversation::default()
                };
                convs.insert(id, (kind.to_string(), nc));
            }
            Some("record") => {
                if seen >= limit {
                    break;
                }
                seen += 1;
                let speaker = v
                    .get("speaker")
                    .and_then(Value::as_str)
                    .unwrap_or("user")
                    .to_string();
                let m = NormMessage {
                    external_id: v
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    author: author(&speaker).to_string(),
                    claimed_at_ms: v
                        .get("claimed_at")
                        .and_then(Value::as_str)
                        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                        .map(jiff::Timestamp::as_millisecond),
                    text: v
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    speaker,
                    meta: serde_json::json!({"demo": true}),
                    ..NormMessage::default()
                };
                let conv = v
                    .get("conversation")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                pending.push((conv, m));
                if pending.len() >= super::run::BATCH {
                    flush(&mut pending, &convs, &mut total)?;
                }
            }
            _ => {}
        }
    }
    flush(&mut pending, &convs, &mut total)?;
    Ok(total)
}
