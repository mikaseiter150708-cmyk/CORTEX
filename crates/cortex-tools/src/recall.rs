//! The seam to the recall engine (05): `recall` and `ask` call a [`RecallEngine`];
//! [`CoreRecall`] is `cortex_core::recall`. The helpers [`lessons`] and [`preferences`] serve
//! `lessons_for` and the resources.

use crate::access::guard_text;
use crate::ctx::{cut, time, Args, Ctx};
use crate::error::{ToolError, ToolResult};
use crate::tools::common::{self, like_any, words};
use rusqlite::params_from_iter;
use serde_json::{json, Value};

/// The recall engine as the tools see it. Both calls get the validated tool input of 07 §2.8.1
/// `recall` / §2.8.2 `ask` and answer the `structuredContent` of those tools.
pub trait RecallEngine: Send + Sync {
    /// `recall`: packed context for a task.
    fn recall(&self, cx: &Ctx<'_>, args: &Value) -> ToolResult<Value>;
    /// `ask`: an answer from the record with sources.
    fn ask(&self, cx: &Ctx<'_>, args: &Value) -> ToolResult<Value>;
}

/// The recall engine of `cortex_core::recall` (05 §18, §19): `recall` and `ask` with its own
/// `recall_log` line. The trait stays as the seam for tests.
#[derive(Debug, Default, Clone, Copy)]
pub struct CoreRecall;

const SEV: &str =
    "CASE severity WHEN 'critical' THEN 4 WHEN 'high' THEN 3 WHEN 'med' THEN 2 ELSE 1 END";

/// Lessons that apply, strongest first (shared with `lessons_for`).
pub fn lessons(
    cx: &Ctx<'_>,
    conn: &rusqlite::Connection,
    task: &str,
    project: Option<&str>,
    min_sev: i64,
    limit: i64,
) -> ToolResult<Vec<Value>> {
    let ws = words(task);
    let (m, margs) = like_any(&["rule", "applies_when", "title", "tool_patterns"], &ws);
    let proj = project.map(|p| {
        format!(
            " AND (project_id IS NULL OR project_id = '{}')",
            p.replace('\'', "")
        )
    });
    let sql = format!(
        "SELECT id, title, rule, applies_when, never_when, severity, confidence, times_triggered, times_violated,
                times_corrected, last_corrected_at, examples, space_id, {SEV} AS sv, ({m}) AS hit
           FROM lessons x WHERE status = 'active' AND {} AND {SEV} >= {min_sev}{}
          ORDER BY hit DESC, sv DESC, strength DESC, updated_at DESC LIMIT {limit}",
        cx.access.derived("x"),
        proj.unwrap_or_default()
    );
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(params_from_iter(margs.iter()), |r| {
        let examples: String = r.get(11)?;
        let ex: Value = serde_json::from_str(&examples).unwrap_or_else(|_| json!([]));
        Ok(json!({
            "ref": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "rule": r.get::<_, String>(2)?,
            "applies_when": r.get::<_, String>(3)?, "never_when": r.get::<_, String>(4)?,
            "severity": r.get::<_, String>(5)?, "confidence": r.get::<_, f64>(6)?,
            "times_triggered": r.get::<_, i64>(7)?, "times_violated": r.get::<_, i64>(8)?,
            "times_corrected": r.get::<_, i64>(9)?,
            "last": r.get::<_, Option<i64>>(10)?.map(crate::ctx::day),
            "examples": ex.as_array().map(|a| a.iter().take(2).cloned().collect::<Vec<_>>()).unwrap_or_default(),
        }))
    })?;
    let mut out: Vec<Value> = rows.collect::<Result<_, _>>()?;
    for l in &mut out {
        let id = l["ref"].as_str().unwrap_or("").to_string();
        let mut st = conn.prepare_cached("SELECT record_id FROM provenance WHERE object_type = 'lesson' AND object_id = ?1 LIMIT 5")?;
        let src: Vec<String> = st
            .query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        l["sources"] = json!(src);
    }
    Ok(out)
}

/// Active preferences with at least `min_strength` (shared with `lessons_for`).
pub fn preferences(
    cx: &Ctx<'_>,
    conn: &rusqlite::Connection,
    min_strength: f64,
    limit: i64,
) -> ToolResult<Vec<Value>> {
    let derived = cx.access.derived_scope("x");
    let mut st = conn.prepare(&format!(
        "SELECT id, statement, scope, strength FROM preferences x WHERE status = 'active' AND strength >= ?1 AND {derived}
          ORDER BY strength DESC, updated_at DESC LIMIT {limit}"
    ))?;
    let rows = st.query_map([min_strength], |r| {
        Ok(
            json!({"ref": r.get::<_, String>(0)?, "statement": r.get::<_, String>(1)?,
                  "scope": r.get::<_, String>(2)?, "strength": r.get::<_, f64>(3)?}),
        )
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn engine_env<'a>(
    cx: &'a Ctx<'_>,
    counter: &'a dyn cortex_core::ingest::chunk::Tokens,
) -> cortex_core::recall::Env<'a> {
    cortex_core::recall::Env {
        now_ms: cx.now(),
        caches: cx.env.caches(),
        embedder: None,
        tokens: counter,
    }
}

fn destination(cx: &Ctx<'_>) -> cortex_core::recall::Destination {
    if cx.client.verified_local() {
        cortex_core::recall::Destination::Local
    } else {
        cortex_core::recall::Destination::Remote
    }
}

fn spaces(args: &Value) -> Option<Vec<String>> {
    let f = args.get("filters")?;
    let mut s = f.list("space")?;
    if f.b("include_unsorted", true) {
        s.push("unsorted".into());
    }
    Some(s)
}

fn engine_err(e: cortex_core::Error) -> ToolError {
    match e {
        cortex_core::Error::Invalid(m) => ToolError::new("INVALID_ARGUMENT", m),
        cortex_core::Error::NotFound(m) => ToolError::not_found(&m),
        other => ToolError::from(other),
    }
}

/// Give every object of the engine's JSON a `ref` next to its `id` (07 names it `ref`).
fn with_refs(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(with_refs),
        Value::Object(o) => {
            if let Some(id) = o.get("id").cloned() {
                o.entry("ref").or_insert(id);
            }
            o.values_mut().for_each(with_refs);
        }
        _ => {}
    }
}

impl RecallEngine for CoreRecall {
    fn recall(&self, cx: &Ctx<'_>, args: &Value) -> ToolResult<Value> {
        use cortex_core::recall::{self, OutputFormat, RecallRequest};
        let enc = recall::tokens::shared().get().map_err(engine_err)?;
        let counter = recall::tokens::Counter(enc);
        let env = engine_env(cx, &counter);
        // carry over (spec 25 §2): the conversation is named; a block that is copied out is always
        // built for a cloud model (§5), whatever the client may read otherwise
        let carry = args.s("mode") == Some("carry_over");
        let copy = args.s("target") == Some("copy");
        let budget_default = if carry {
            i64::from(recall::carry::BUDGET)
        } else {
            2000
        };
        let req = RecallRequest {
            query: args.s("query").unwrap_or("").to_string(),
            client: cx.client.slug.clone(),
            destination: Some(if copy {
                recall::Destination::Remote
            } else {
                destination(cx)
            }),
            session_id: cx.session.clone(),
            project_hint: if carry {
                None
            } else {
                args.s("project").map(str::to_string)
            },
            files: args.list("files").unwrap_or_default(),
            budget_tokens: u32::try_from(args.i("budget_tokens", budget_default)).unwrap_or(2000),
            mode: if carry {
                recall::RecallMode::CarryOver
            } else {
                recall::RecallMode::Full
            },
            source_conversation: args.s("source_conversation").map(str::to_string),
            format: if args.s("format") == Some("json") {
                OutputFormat::Json
            } else {
                OutputFormat::Text
            },
            include: args.list("include"),
            spaces: spaces(args),
            // the door it came through (spec 25 §2: no new value); a plain recall keeps its `mcp`
            channel: if carry {
                match cx.surface {
                    "cli" => "cli",
                    "hook" => "hook",
                    "app" => "ui",
                    "api" => "api",
                    _ => "mcp",
                }
            } else {
                "mcp"
            }
            .into(),
            tool: if carry {
                recall::carry::TOOL.into()
            } else {
                "recall".into()
            },
            ..RecallRequest::default()
        };
        let answer = recall::recall(&*cx.reader()?, &env, &req).map_err(engine_err)?;
        recall::log::write(&cx.env.db().writer(), &req, &answer, cx.now()).map_err(engine_err)?;
        let mut v = recall::to_json(&answer);
        with_refs(&mut v);
        if let Value::Object(o) = &mut v {
            o.insert("recall".into(), json!(answer.recall_id));
            o.insert("packed".into(), json!(answer.text));
            o.insert("partial".into(), json!(!answer.degraded.is_empty()));
            o.entry("warnings")
                .or_insert_with(|| json!(answer.degraded));
        }
        Ok(v)
    }

    fn ask(&self, cx: &Ctx<'_>, args: &Value) -> ToolResult<Value> {
        use cortex_core::recall::{self, ask::AskRequest};
        if args.b("require_ai", false) {
            return Err(ToolError::new(
                "FEATURE_DISABLED",
                "no language model is set up for answers",
            )
            .hint("Choose an answer model in CORTEX → Settings → AI, or ask without require_ai."));
        }
        let enc = recall::tokens::shared().get().map_err(engine_err)?;
        let counter = recall::tokens::Counter(enc);
        let env = engine_env(cx, &counter);
        let req = AskRequest {
            question: args.s("question").unwrap_or("").to_string(),
            client: cx.client.slug.clone(),
            destination: Some(destination(cx)),
            world_knowledge: args.b("world_knowledge", false),
            max_sources: usize::try_from(args.i("max_sources", 12)).unwrap_or(12),
            spaces: spaces(args),
            session_id: cx.session.clone(),
            channel: "mcp".into(),
            ..AskRequest::default()
        };
        let r = recall::ask::ask(&*cx.reader()?, &env, &req, None).map_err(engine_err)?;
        recall::log::write(&cx.env.db().writer(), &r.request, &r.recall, cx.now())
            .map_err(engine_err)?;
        let mut withheld = 0u64;
        let mut used = Vec::new();
        for c in &r.answer.citations {
            let rec = c
                .record_ids
                .first()
                .map(|id| common::load(&*cx.reader()?, id))
                .transpose()?
                .flatten();
            let (author, created, seal, space, reaction) = match &rec {
                Some(rc) => (
                    rc.author.clone(),
                    time(rc.created_at),
                    rc.seal.clone(),
                    cx.access.name(rc.space.as_deref()),
                    rc.reaction.clone(),
                ),
                None => (
                    "machine".into(),
                    c.date.clone().unwrap_or_default(),
                    "claimed".into(),
                    None,
                    None,
                ),
            };
            let excerpt = guard_text(
                &cut(&c.quote, 400),
                rec.as_ref().and_then(|r| r.sealed_category.as_deref()),
                &mut withheld,
            );
            used.push(json!({"ref": c.record_ids.first().cloned().unwrap_or_else(|| c.id.clone()), "n": c.n, "type": c.kind,
                "object": c.id, "conversation": rec.as_ref().and_then(|r| r.conversation.clone()), "author": author,
                "reaction": reaction, "excerpt": excerpt, "created_at": created, "seal": seal, "space": space, "score": 1.0}));
        }
        let claims: Vec<Value> = r
            .answer
            .citations
            .iter()
            .map(|c| json!({"text": c.quote, "sources": c.record_ids}))
            .collect();
        Ok(json!({
            "answer": r.answer.answer, "mode": r.answer.mode, "found": r.answer.found, "claims": claims, "used": used,
            "uncited": r.answer.uncited, "model": r.answer.model,
            "tokens": {"in": r.answer.tokens.tokens_in, "out": r.answer.tokens.tokens_out},
            "cost": {"amount": r.answer.cost, "currency": "USD"}, "recall_id": r.answer.recall_id,
            "hidden": serde_json::to_value(&r.recall.hidden).unwrap_or(Value::Null),
            "withheld_count": u64::from(r.recall.withheld_count) + withheld, "degraded": r.answer.degraded,
        }))
    }
}
