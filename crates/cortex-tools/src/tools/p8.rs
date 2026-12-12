//! Phase 8 tools (02 §6.9, §7.4, §8.5): `studio_create`, `studio_get`, `research`, `reader_save`,
//! `highlights`. Everything an agent gets is read with **its** rights (space access, locality); what
//! it makes is `author = machine`. The web part of `research` runs only when the person switched the
//! way out on and the agent may send things off the Mac; `reader_save` only when the person allowed
//! agents to save pages.

use crate::ctx::{Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use cortex_core::ledger::Ledger;
use serde_json::{json, Value};

fn core_err(e: cortex_core::Error) -> ToolError {
    match e {
        cortex_core::Error::Invalid(m) => ToolError::new("INVALID_ARGUMENT", m),
        other => ToolError::from(other),
    }
}

/// `studio_create(format, selection, options?)` (02 §6.9): makes the output now (the No-AI way of
/// the service; a model run would be queued as a job) and answers its id.
pub fn studio_create(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let req: cortex_core::studio::Request = serde_json::from_value(json!({
        "format": args.s("format").unwrap_or_default(),
        "selection": args.get("selection").cloned().unwrap_or(Value::Null),
        "options": args.get("options").cloned().unwrap_or(Value::Null),
    }))
    .map_err(|e| ToolError::invalid("/selection", format!("not a selection: {e}")))?;
    let slug = cx.client.slug.clone();
    let now = cx.now();
    let o = cx.write(|conn| {
        let l = Ledger::load(conn, cx.env.clock()).map_err(|e| core_err(e.into()))?;
        let deps = cortex_core::studio::Deps {
            ledger: Some(&l),
            viewer: Some(&slug),
            home: Some(cx.env.home()),
            ..cortex_core::studio::Deps::default()
        };
        cortex_core::studio::run(conn, &req, &deps, "machine", now).map_err(core_err)
    })?;
    let text = format!(
        "{} made ({} version {}, {} sources{}). Read it with studio_get.",
        o.title,
        o.mode,
        o.version,
        o.live.len(),
        if o.dropped_statements > 0 {
            format!(", {} statements dropped (no source)", o.dropped_statements)
        } else {
            String::new()
        }
    );
    Ok(Out::new(
        json!({"id": o.id, "status": "done", "job": Value::Null, "format": o.format, "title": o.title,
               "mode": o.mode, "dropped_statements": o.dropped_statements, "version": o.version, "text": text}),
        text,
    )
    .links(vec![o.id]))
}

/// `studio_get(id)`: an output, when every entry it quotes is one this agent may read.
pub fn studio_get(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let id = args.s("id").unwrap_or_default().to_string();
    let conn = cx.reader()?;
    let o = cortex_core::studio::get(&conn, &id).map_err(|e| match e {
        cortex_core::Error::NotFound(_) => ToolError::not_found(&id),
        other => core_err(other),
    })?;
    let mut st = conn
        .prepare("SELECT space_id, hidden FROM records WHERE id = ?1")
        .map_err(|e| ToolError::from(cortex_core::Error::from(e)))?;
    let mut closed = 0u32;
    for f in o.body["footnotes"].as_array().into_iter().flatten() {
        if f["unit_type"] != "record" {
            continue;
        }
        let unit = f["unit_id"].as_str().unwrap_or_default();
        let row: Option<(Option<String>, i64)> =
            st.query_row([unit], |r| Ok((r.get(0)?, r.get(1)?))).ok();
        if let Some((space, hidden)) = row {
            if hidden == 1 || !cx.access.can_read(space.as_deref()) {
                closed += 1;
            }
        }
    }
    if closed > 0 {
        return Err(ToolError::new(
            "NOT_FOUND",
            format!("this output quotes {closed} entries you may not read"),
        )
        .hint("Make your own with studio_create; it reads only what you may read."));
    }
    let text = match cortex_core::studio::markdown(&conn, &id) {
        Ok(md) => md,
        Err(_) => format!(
            "{} ({}): see structuredContent.output.body",
            o.title, o.format
        ),
    };
    let links: Vec<String> = o.body["footnotes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["unit_id"].as_str().map(str::to_string))
        .take(10)
        .collect();
    let v = serde_json::to_value(&o).map_err(|e| ToolError::new("INTERNAL", e.to_string()))?;
    Ok(Out::new(json!({"output": v, "text": text}), text).links(links))
}

/// `research(question, depth?, selection?, web?)` (02 §7.4).
pub fn research(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let web = args.b("web", false);
    let conn = cx.reader()?;
    let provider = if web {
        if !cx.client.outbound {
            return Err(ToolError::new(
                "WRITE_FORBIDDEN",
                format!(
                    "{} may not send anything off the Mac",
                    cx.client.display_name
                ),
            ));
        }
        match cortex_core::research::web::from_settings(&conn).map_err(core_err)? {
            Some(p) => Some(p),
            None => {
                return Err(ToolError::new(
                    "FEATURE_DISABLED",
                    format!(
                        "{}: web research is off",
                        cortex_core::research::CODE_WEB_OFF
                    ),
                )
                .hint("The user can turn on \u{201c}Research web search\u{201d} in CORTEX \u{2192} Settings \u{2192} What can leave this Mac. Ask again with web: false to use the record only."))
            }
        }
    } else {
        None
    };
    let req: cortex_core::research::Request = serde_json::from_value(json!({
        "question": args.s("question").unwrap_or_default(),
        "depth": args.s("depth").unwrap_or("quick"),
        "selection": args.get("selection").cloned(),
        "web": web,
        "client": cx.client.slug,
    }))
    .map_err(|e| ToolError::invalid("/selection", format!("not a selection: {e}")))?;
    let enc = cortex_core::recall::tokens::shared()
        .get()
        .map_err(core_err)?;
    let counter = cortex_core::recall::tokens::Counter(enc);
    let env = cortex_core::recall::Env {
        now_ms: cx.now(),
        caches: cx.env.caches(),
        embedder: None,
        tokens: &counter,
    };
    let p = cortex_core::research::prepare(&conn, &env, &req, provider.as_deref(), None, cx.now())
        .map_err(core_err)?;
    drop(conn);
    let run =
        cx.write(|c| cortex_core::research::keep(c, p, "machine", cx.now()).map_err(core_err))?;
    let date = cortex_core::recall::ask::long_date(cx.now(), &jiff::tz::TimeZone::system(), false);
    let text = cortex_core::research::markdown(&run, &date);
    let links: Vec<String> = run
        .answer
        .own
        .iter()
        .map(|o| o.id.clone())
        .take(10)
        .collect();
    let a =
        serde_json::to_value(&run.answer).map_err(|e| ToolError::new("INTERNAL", e.to_string()))?;
    Ok(Out::new(json!({"id": run.id, "answer": a, "text": text}), text).links(links))
}

/// The setting that lets agents save pages (02 §8.5).
pub const AGENT_FETCH: &str = "reader.agent_fetch";

/// `reader_save(url)` (02 §8.5): loads the page once, only when the person allowed it.
pub fn reader_save(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let url = args.s("url").unwrap_or_default().to_string();
    let allowed = cortex_core::db::get_setting(&*cx.reader()?, AGENT_FETCH)
        .map_err(core_err)?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !allowed {
        return Err(ToolError::new(
            "FEATURE_DISABLED",
            "agents may not save pages to the Reader",
        )
        .hint("The user can allow it in CORTEX \u{2192} Settings \u{2192} What can leave this Mac (Reader pages for AI agents)."));
    }
    if !cx.access.can_write(None) {
        return Err(ToolError::new(
            "WRITE_FORBIDDEN",
            format!("{} may not add entries", cx.client.display_name),
        ));
    }
    let (html, final_url) =
        cortex_core::reader::Fetcher::fetch(&cortex_core::reader::WebFetcher, &url)
            .map_err(core_err)?;
    let it = cx.write(|conn| {
        let l = Ledger::load(conn, cx.env.clock()).map_err(|e| core_err(e.into()))?;
        cortex_core::reader::save_html(conn, &l, &html, Some(&final_url), cx.now())
            .map_err(core_err)
    })?;
    let text = format!(
        "Saved \u{201c}{}\u{201d} to the Reader ({} paragraphs).",
        it.title, it.paragraphs
    );
    Ok(Out::new(
        json!({"item": {"id": it.id, "title": it.title, "url": it.url, "paragraphs": it.paragraphs}, "text": text}),
        text,
    )
    .links(vec![it.id]))
}

/// `highlights(query?, since?)` (02 §8.5): the person's highlights this agent may read.
pub fn highlights(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let since = args.get("since").and_then(Value::as_i64);
    let all = cortex_core::reader::highlights(
        &conn,
        args.s("query").filter(|q| !q.trim().is_empty()),
        since,
        200,
    )
    .map_err(core_err)?;
    let mut st = conn
        .prepare("SELECT space_id FROM records WHERE id = ?1")
        .map_err(|e| ToolError::from(cortex_core::Error::from(e)))?;
    let mut out = Vec::new();
    let mut withheld = 0i64;
    for h in all {
        let space: Option<String> = st.query_row([&h.record_id], |r| r.get(0)).ok().flatten();
        if !cx.access.can_read(space.as_deref()) {
            withheld += 1;
            continue;
        }
        out.push(h);
        if out.len() >= 50 {
            break;
        }
    }
    let text = if out.is_empty() {
        "No highlights.".to_string()
    } else {
        out.iter()
            .map(|h| {
                format!(
                    "\u{201c}{}\u{201d} \u{2014} {} ({})",
                    h.text,
                    h.title,
                    cortex_core::recall::pack::day(h.created_at, &jiff::tz::TimeZone::system())
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let links: Vec<String> = out.iter().map(|h| h.record_id.clone()).take(10).collect();
    let v = serde_json::to_value(&out).map_err(|e| ToolError::new("INTERNAL", e.to_string()))?;
    Ok(Out::new(
        json!({"highlights": v, "withheld_count": withheld, "text": text}),
        text,
    )
    .links(links))
}
