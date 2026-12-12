//! Tool handlers and the call path every door shares: input check against the schema, the class
//! rules of 07 §2.4, the handler, `recall_log` and the `recall.*` events for reads (07 §2.8), and the
//! audit row in `tool_calls` (without content, input hash only). Lock and approval are the door's
//! part (they may wait).

pub mod admin;
pub mod common;
pub mod entries;
pub mod find;
pub mod memory;
pub mod notes;
pub mod p6b;
pub mod p8;
pub mod special;
pub mod superset;
pub mod undo;
pub mod window;
pub mod write;

use crate::access::Access;
use crate::clients::Client;
use crate::ctx::{Ctx, Env, Out};
use crate::error::{ToolError, ToolResult};
use crate::registry::{self, Class, ToolSpec};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

type Handler = fn(&Ctx<'_>, &Value) -> ToolResult<Out>;

/// The handler of a tool.
#[must_use]
pub fn handler(name: &str) -> Option<Handler> {
    Some(match name {
        "recall" => memory::recall,
        "lessons_for" => memory::lessons_for,
        "search" => memory::search,
        "get_note" => memory::get_note,
        "list_notes" => memory::list_notes,
        "remember" => memory::remember,
        "correct" => memory::correct,
        "decide" => memory::decide,
        "graph_neighbors" => memory::graph_neighbors,
        "timeline" => memory::timeline,
        "feedback" => memory::feedback,
        "directions" => memory::directions,
        "dead_ends" => memory::dead_ends,
        "record_outcome" => memory::record_outcome,
        "prove" => memory::prove,
        "ask" => find::ask,
        "find_files" => find::find_files,
        "first_mention" => find::first_mention,
        "what_next" => find::what_next,
        "open_entry" => entries::open_entry,
        "thread" => entries::thread,
        "replies" => entries::replies,
        "preview_file" => entries::preview_file,
        "edit_entry" => entries::edit_entry,
        "read_note" => notes::read_note,
        "propose_folders" => notes::propose_folders,
        "make_folder" => notes::make_folder,
        "file_entries" => notes::file_entries,
        "merge_folders" => notes::merge_folders,
        "refresh_stale_notes" => notes::refresh_stale_notes,
        "propose_schemas" => notes::propose_schemas,
        "run_schema" => notes::run_schema,
        "compare_runs" => notes::compare_runs,
        "coverage" => notes::coverage,
        "show_view" => window::show_view,
        "build_table" => window::build_table,
        "highlight" => window::highlight,
        "set_period" => window::set_period,
        "open_timeline" => window::open_timeline,
        "read_window" => window::read_window,
        "undo" => undo::undo,
        "import" => admin::import,
        "import_status" => admin::import_status,
        "add_exclusion" => admin::add_exclusion,
        "mark_not_mine" => admin::mark_not_mine,
        "backup" => admin::backup,
        "timestamp" => admin::timestamp,
        "check_resume" => special::check_resume,
        "bridges" => special::bridges,
        "range" => special::range,
        "usage_summary" => special::usage_summary,
        "council" => p6b::council,
        "best_model" => p6b::best_model,
        "session_swarm" => p6b::session_swarm,
        "make_cards" => special::make_cards,
        "due_cards" => special::due_cards,
        "review_stats" => special::review_stats,
        "canvas_create" => superset::canvas_create,
        "canvas_add" => superset::canvas_add,
        "canvas_fill" => superset::canvas_fill,
        "collection_query" => superset::collection_query,
        "set_field" => superset::set_field,
        "get_block" => superset::get_block,
        "append_block" => superset::append_block,
        "studio_create" => p8::studio_create,
        "studio_get" => p8::studio_get,
        "research" => p8::research,
        "reader_save" => p8::reader_save,
        "highlights" => p8::highlights,
        _ => return None,
    })
}

/// Switched-on features that decide whether some tools are listed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Features {
    /// Timestamps on (06 §4.5).
    pub timestamp: bool,
    /// Backups on.
    pub backup: bool,
}

/// Read the feature switches.
pub fn features(conn: &Connection) -> ToolResult<Features> {
    Ok(Features {
        timestamp: cortex_core::stamp::settings(conn)?.enabled,
        backup: cortex_core::db::get_setting(conn, "backup.enabled")?
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

/// Why a client may not use a tool at all (`None` = it may). Such tools are left out of
/// `tools/list` (07 §2.1 "Tool-Liste dynamisch").
#[must_use]
pub fn refusal(
    spec: &ToolSpec,
    client: &Client,
    access: &Access,
    f: Features,
) -> Option<ToolError> {
    if spec.ui && !client.ui_control {
        return Some(
            ToolError::new(
                "FEATURE_DISABLED",
                format!("{} may not control the window", client.display_name),
            )
            .hint(format!(
                "Allow it in CORTEX → Settings → AI agents → {} → may control the window.",
                client.display_name
            )),
        );
    }
    match spec.feature {
        Some("timestamp") if !f.timestamp => {
            return Some(ToolError::new("FEATURE_DISABLED", "timestamps are off"))
        }
        Some("backup") if !f.backup => {
            return Some(ToolError::new("FEATURE_DISABLED", "backup is off"))
        }
        _ => {}
    }
    match spec.class {
        Class::Write if !access.writes_anywhere() => Some(ToolError::new(
            "WRITE_FORBIDDEN",
            format!("{} may only read", client.display_name),
        )),
        Class::Admin if !client.admin => Some(
            ToolError::new(
                "WRITE_FORBIDDEN",
                format!("{} may not look after the record", client.display_name),
            )
            .hint(format!(
                "Allow admin tools in CORTEX → Settings → AI agents → {}.",
                client.display_name
            )),
        ),
        Class::Outbound if !client.outbound => Some(ToolError::new(
            "WRITE_FORBIDDEN",
            format!("{} may not send anything off the Mac", client.display_name),
        )),
        _ => None,
    }
}

/// The `tools/list` of a client.
pub fn list(conn: &Connection, client: &Client) -> ToolResult<Vec<Value>> {
    let access = Access::load(conn, client)?;
    let f = features(conn)?;
    Ok(registry::all()
        .iter()
        .filter(|t| refusal(t, client, &access, f).is_none())
        .map(ToolSpec::listing)
        .collect())
}

fn channel(surface: &str) -> &'static str {
    match surface {
        "mcp" => "mcp",
        "hook" => "hook",
        "proxy" => "proxy",
        "cli" | "cli-human" => "cli",
        "app" => "ui",
        _ => "api",
    }
}

fn surface_of(surface: &str) -> &'static str {
    match surface {
        "mcp" => "mcp",
        "cli" | "cli-human" => "cli",
        "hook" => "hook",
        "proxy" => "proxy",
        "app" => "app",
        "plugin" => "plugin",
        _ => "api",
    }
}

fn query_of(args: &Value) -> Option<String> {
    [
        "query", "task", "question", "topic", "id", "title", "entry_id",
    ]
    .iter()
    .find_map(|k| args.get(*k).and_then(Value::as_str))
    .map(|s| crate::ctx::cut(s, 2000))
}

/// The reads of one call: `recall_log` and `recall_items` (07 §2.8, 05).
fn log_read(
    conn: &Connection,
    cx: &Ctx<'_>,
    spec: &ToolSpec,
    args: &Value,
    out: &Out,
    latency: i64,
) -> ToolResult<()> {
    let Some(rid) = &cx.recall_id else {
        return Ok(());
    };
    let returned: Vec<Value> = out
        .links
        .iter()
        .take(200)
        .map(|r| json!({"t": write::type_of(r).unwrap_or("record"), "id": r}))
        .collect();
    let packed = out
        .structured
        .get("packed")
        .and_then(Value::as_str)
        .map(|p| crate::ctx::cut(p, 64_000));
    let tokens = out
        .structured
        .get("tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let withheld = out
        .structured
        .get("withheld_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    conn.execute(
        "INSERT INTO recall_log(id, client, client_id, channel, tool, query, task, budget_tokens, returned, packed_text, tokens,
            withheld_count, latency_ms, created_at, session_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            rid,
            cx.client.slug,
            cx.client.id,
            channel(cx.surface),
            spec.name,
            query_of(args),
            args.get("task").and_then(Value::as_str),
            args.get("budget_tokens").and_then(Value::as_i64),
            Value::Array(returned).to_string(),
            packed,
            tokens,
            withheld,
            latency,
            cx.now(),
            cx.session,
        ],
    )?;
    for (rank, r) in out.links.iter().take(200).enumerate() {
        let section = match r.split('_').next() {
            Some("les") => "LESSONS",
            Some("pref") => "PREFERENCES",
            Some("dec") => "DECISIONS",
            Some("dead") => "DEAD_ENDS",
            Some("note") => "CONTEXT",
            _ => "EVIDENCE",
        };
        conn.execute(
            "INSERT OR IGNORE INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) VALUES (?1, ?2, ?3, ?4, ?5, 0, 0)",
            params![rid, i64::try_from(rank).unwrap_or(0), write::type_of(r).unwrap_or("record"), r, section],
        )?;
    }
    conn.execute(
        "UPDATE agent_clients SET last_read_at = ?2 WHERE id = ?1",
        params![cx.client.id, cx.now()],
    )?;
    Ok(())
}

/// The call arrived (13 §2.1, tests 12–13): its row stands as `running` until it is answered, so
/// `SERVING · N CALLS OPEN` counts it, and the Constellation hears of it at once (`tool.call`).
fn open_call(env: &dyn Env, client: &Client, surface: &str, tool: &str) -> Option<i64> {
    let at = env.now();
    let id = {
        let w = env.db().writer();
        w.execute(
            "INSERT INTO tool_calls(client_id, surface, tool, status, created_at) VALUES (?1, ?2, ?3, 'running', ?4)",
            params![client.id, surface_of(surface), tool, at],
        )
        .ok()
        .map(|_| w.last_insert_rowid())
    };
    if let Some(id) = id {
        env.emit(
            "tool.call",
            json!({"id": id, "client": client.id, "tool": tool, "phase": "start", "at": at}),
        );
    }
    id
}

#[allow(clippy::too_many_arguments, reason = "one audit row")]
fn audit(
    env: &dyn Env,
    client: &Client,
    surface: &str,
    tool: &str,
    args: &Value,
    err: Option<&ToolError>,
    latency: i64,
    recall: Option<&str>,
    open: Option<i64>,
) {
    let hash = crate::confirm::input_hash(tool, args);
    let status = if err.is_some() { "error" } else { "ok" };
    {
        let w = env.db().writer();
        let updated = open.is_some_and(|id| {
            w.execute(
                "UPDATE tool_calls SET input_hash = ?2, status = ?3, error_code = ?4, latency_ms = ?5, recall_id = ?6 WHERE id = ?1",
                params![id, hash, status, err.map(|e| e.code), latency, recall],
            )
            .unwrap_or(0)
                == 1
        });
        if !updated {
            let _ = w.execute(
                "INSERT INTO tool_calls(client_id, surface, tool, input_hash, status, error_code, latency_ms, recall_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    client.id,
                    surface_of(surface),
                    tool,
                    hash,
                    status,
                    err.map(|e| e.code),
                    latency,
                    recall,
                    env.now()
                ],
            );
        }
    }
    if let Some(id) = open {
        env.emit(
            "tool.call",
            json!({"id": id, "client": client.id, "tool": tool, "phase": "end", "status": status, "latency_ms": latency, "at": env.now()}),
        );
    }
}

/// Call a tool through any door: schema check, class rules, handler, logs. Lock, rate limit and
/// approval are checked by the door before.
pub fn invoke(
    env: &dyn Env,
    client: &Client,
    surface: &'static str,
    session: Option<String>,
    name: &str,
    args: &Value,
) -> ToolResult<Out> {
    let t0 = std::time::Instant::now();
    let spec = registry::get(name)
        .ok_or_else(|| ToolError::new("NOT_FOUND", format!("unknown tool {name}")))?;
    let open = open_call(env, client, surface, spec.name);
    let args = if args.is_null() {
        json!({})
    } else {
        args.clone()
    };
    let result = (|| {
        crate::schema::validate(&spec.input, &args, "")?;
        let (access, f) = {
            let conn = env.db().reader()?;
            (Access::load(&conn, client)?, features(&conn)?)
        };
        if let Some(e) = refusal(&spec, client, &access, f) {
            return Err(e);
        }
        let handler =
            handler(spec.name).ok_or_else(|| ToolError::new("NOT_FOUND", "no handler"))?;
        let recall_id = (spec.class == Class::Read).then(|| cortex_core::ids::new_id("rcl"));
        let cx = Ctx {
            env,
            client: client.clone(),
            access,
            surface,
            session: session.clone(),
            recall_id: recall_id.clone(),
        };
        if let Some(r) = &recall_id {
            env.emit("recall.started", json!({"recall": r, "client": client.slug, "query_preview": query_of(&args).map(|q| crate::ctx::cut(&q, 80)), "surface": surface, "tool": spec.name}));
        }
        let out = handler(&cx, &args)?;
        // `recall` and `ask` are logged by the engine itself (05 §18.12) under its own id
        let engine_id = ["recall", "recall_id"]
            .iter()
            .find_map(|k| out.structured.get(*k).and_then(Value::as_str))
            .filter(|_| matches!(spec.name, "recall" | "ask"))
            .map(str::to_string);
        let recall_id = engine_id.clone().or(recall_id);
        if let Some(r) = &recall_id {
            let latency = i64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
            if engine_id.is_none() {
                let w = env.db().writer();
                log_read(&w, &cx, &spec, &args, &out, latency)?;
            }
            for chunk in out.links.chunks(64) {
                env.emit("recall.read", json!({"recall": r, "ids": chunk}));
            }
            env.emit("recall.done", json!({"recall": r, "returned": out.links.len(), "tokens": out.structured.get("tokens").cloned().unwrap_or(json!(0)), "latency_ms": latency}));
        }
        Ok((out, recall_id))
    })();
    let latency = i64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
    match result {
        Ok((out, rid)) => {
            audit(
                env,
                client,
                surface,
                spec.name,
                &args,
                None,
                latency,
                rid.as_deref(),
                open,
            );
            Ok(out)
        }
        Err(e) => {
            audit(
                env,
                client,
                surface,
                spec.name,
                &args,
                Some(&e),
                latency,
                None,
                open,
            );
            Err(e)
        }
    }
}

/// A context for calls outside a tool (resources, prompts, completions).
pub fn context<'a>(
    env: &'a dyn Env,
    client: &Client,
    surface: &'static str,
    session: Option<String>,
) -> ToolResult<Ctx<'a>> {
    let access = {
        let conn = env.db().reader()?;
        Access::load(&conn, client)?
    };
    Ok(Ctx {
        env,
        client: client.clone(),
        access,
        surface,
        session,
        recall_id: None,
    })
}
