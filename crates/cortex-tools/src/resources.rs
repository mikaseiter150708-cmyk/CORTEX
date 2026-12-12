//! MCP resources (07 §2.9) and prompts (§2.10). Reading is subject to approval and space rights
//! exactly like `read` tools; the door checks those before calling here.

use crate::ctx::{cut, day, time, Args, Ctx};
use crate::error::{ToolError, ToolResult};
use crate::recall::{lessons, preferences};
use crate::tools::common;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

/// Fixed resources (`resources/list`).
#[must_use]
pub fn list() -> Vec<Value> {
    vec![
        json!({"uri": "cortex://lessons", "name": "lessons", "title": "Lessons", "mimeType": "text/markdown",
               "description": "Every active lesson, most severe first: rule, when, not when, reference.",
               "annotations": {"audience": ["assistant"], "priority": 1.0}}),
        json!({"uri": "cortex://preferences", "name": "preferences", "title": "Preferences", "mimeType": "text/markdown",
               "description": "Active preferences, global and by space or project."}),
        json!({"uri": "cortex://brief/today", "name": "brief_today", "title": "Morning brief", "mimeType": "text/markdown",
               "description": "Today's brief: what came in, what is open, new lessons."}),
    ]
}

/// Resource templates (`resources/templates/list`).
#[must_use]
pub fn templates() -> Vec<Value> {
    vec![
        json!({"uriTemplate": "cortex://project/{name}", "name": "project", "title": "Project brief", "mimeType": "text/markdown",
               "description": "State, open points, decisions, critical lessons, dead ends and recent activity of a project."}),
        json!({"uriTemplate": "cortex://note/{id}", "name": "note", "title": "Note", "mimeType": "text/markdown",
               "description": "A note's body with its frontmatter."}),
        json!({"uriTemplate": "cortex://entry/{id}", "name": "entry", "title": "Entry", "mimeType": "text/markdown",
               "description": "One entry with an authorship header."}),
        json!({"uriTemplate": "cortex://carry/{conv}", "name": "carry", "title": "Carry over", "mimeType": "text/plain",
               "description": "Continue a conversation the user had with another AI: where it came from, the user's own last words, what is open, and the decisions, dead ends, lessons and preferences behind it. Every line has a reference; nothing is summarised by a model."}),
    ]
}

/// May this URI be subscribed (07 §2.9 "Abo")? A carry over is read once, like an entry.
#[must_use]
pub fn subscribable(uri: &str) -> bool {
    !uri.starts_with("cortex://entry/")
        && !uri.starts_with("cortex://carry/")
        && uri.starts_with("cortex://")
}

/// The carry-over block of a conversation for the calling client (spec 25): its own rights and
/// locality, the recall log line of every recall.
fn carry_block(cx: &Ctx<'_>, conv: &str) -> ToolResult<String> {
    let conv = percent_decode(conv);
    if !conv.starts_with("conv_") {
        return Err(ToolError::not_found(&conv));
    }
    let v = cx.env.recall().recall(
        cx,
        &json!({"mode": "carry_over", "source_conversation": conv}),
    )?;
    Ok(v["packed"].as_str().unwrap_or("").to_string())
}

fn lessons_md(cx: &Ctx<'_>) -> ToolResult<String> {
    let conn = cx.reader()?;
    let ls = lessons(cx, &conn, "", None, 1, 200)?;
    let mut s = String::from("# Lessons\n\n");
    for l in &ls {
        s.push_str(&format!(
            "- [{}] {}",
            l["severity"].as_str().unwrap_or(""),
            l["rule"].as_str().unwrap_or("")
        ));
        let (w, n) = (
            l["applies_when"].as_str().unwrap_or(""),
            l["never_when"].as_str().unwrap_or(""),
        );
        if !w.is_empty() || !n.is_empty() {
            s.push_str(&format!(" (when: {w}; not when: {n})"));
        }
        s.push_str(&format!(" [{}]\n", l["ref"].as_str().unwrap_or("")));
    }
    if ls.is_empty() {
        s.push_str("No lessons yet.\n");
    }
    Ok(s)
}

fn prefs_md(cx: &Ctx<'_>) -> ToolResult<String> {
    let conn = cx.reader()?;
    let ps = preferences(cx, &conn, 0.0, 200)?;
    let mut s = String::from("# Preferences\n");
    for scope in ["global", "space", "project"] {
        let these: Vec<&Value> = ps.iter().filter(|p| p["scope"] == scope).collect();
        if these.is_empty() {
            continue;
        }
        s.push_str(&format!("\n## {scope}\n"));
        for p in these {
            s.push_str(&format!(
                "- {} [{}]\n",
                p["statement"].as_str().unwrap_or(""),
                p["ref"].as_str().unwrap_or("")
            ));
        }
    }
    Ok(s)
}

/// The project brief (same shape as the SessionStart hook, 07 §3.3).
pub fn project_md(cx: &Ctx<'_>, name: &str) -> ToolResult<String> {
    let conn = cx.reader()?;
    let id = common::project(&conn, name)?.ok_or_else(|| ToolError::not_found(name))?;
    let (pname, status, space, last): (String, String, Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT name, status, space_id, last_active FROM projects WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    if space.is_some() && !cx.access.can_read(space.as_deref()) {
        return Err(ToolError::new(
            "SPACE_FORBIDDEN",
            format!(
                "{} may not read this project's space",
                cx.client.display_name
            ),
        ));
    }
    let mut s = format!(
        "# {pname}\n\nStatus: {status}. Last activity: {}.\n",
        last.map_or_else(|| "unknown".into(), day)
    );
    s.push_str("\n## Decisions\n");
    let mut st = conn.prepare("SELECT id, title, decision FROM decisions WHERE status = 'active' AND scope = 'project' AND scope_id = ?1 ORDER BY decided_at DESC LIMIT 10")?;
    for r in st.query_map([&id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (i, t, d) = r?;
        s.push_str(&format!("- {t}: {d} [{i}]\n"));
    }
    s.push_str("\n## Critical lessons\n");
    for l in lessons(cx, &conn, "", Some(&id), 3, 10)? {
        s.push_str(&format!(
            "- [{}] {} [{}]\n",
            l["severity"].as_str().unwrap_or(""),
            l["rule"].as_str().unwrap_or(""),
            l["ref"].as_str().unwrap_or("")
        ));
    }
    s.push_str("\n## Dead ends\n");
    let mut st = conn.prepare("SELECT id, statement, reason FROM dead_ends WHERE project_id = ?1 ORDER BY updated_at DESC LIMIT 10")?;
    for r in st.query_map([&id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (i, t, d) = r?;
        s.push_str(&format!("- {t} — {d} [{i}]\n"));
    }
    s.push_str("\n## Open directions\n");
    let mut st = conn.prepare("SELECT id, statement FROM directions WHERE project_id = ?1 AND status = 'open' ORDER BY strength DESC LIMIT 10")?;
    for r in st.query_map([&id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (i, t) = r?;
        s.push_str(&format!("- {t} [{i}]\n"));
    }
    Ok(s)
}

fn note_md(cx: &Ctx<'_>, id: &str) -> ToolResult<String> {
    let conn = cx.reader()?;
    let row: Option<(String, String, Option<String>, i64, i64, String)> = conn
        .query_row(
            "SELECT title, body_md, space_id, created_at, updated_at, created_by FROM notes WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let (title, body, space, created, updated, by) = row.ok_or_else(|| ToolError::not_found(id))?;
    if space.is_some() && !cx.access.can_read(space.as_deref()) {
        return Err(ToolError::new(
            "SPACE_FORBIDDEN",
            format!("{} may not read this note's space", cx.client.display_name),
        ));
    }
    Ok(format!(
        "---\nid: {id}\ntitle: \"{}\"\ncreated: {}\nupdated: {}\ncreated_by: {by}\n---\n\n{body}",
        title.replace('"', "'"),
        time(created),
        time(updated)
    ))
}

fn entry_md(cx: &Ctx<'_>, id: &str) -> ToolResult<String> {
    let conn = cx.reader()?;
    let rid = crate::ctx::record_id(&conn, id)?;
    let ok = conn
        .query_row(
            &format!(
                "SELECT 1 FROM records r WHERE r.id = ?1 AND {}",
                cx.access.records("r")
            ),
            [&rid],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    let rec = common::load(&conn, &rid)?.ok_or_else(|| ToolError::not_found(id))?;
    if !ok {
        return Err(ToolError::new(
            "SPACE_FORBIDDEN",
            format!("{} may not read this entry's space", cx.client.display_name),
        ));
    }
    let mut w = 0;
    let text = crate::access::guard_text(&rec.text, rec.sealed_category.as_deref(), &mut w);
    Ok(format!(
        "{} · {} · {} · seq {} · {}\n\n{text}",
        crate::ctx::who(&rec.author, rec.speaker_name.as_deref()),
        time(rec.created_at),
        rec.source,
        rec.seq.unwrap_or(0),
        rec.seal
    ))
}

fn brief_md(cx: &Ctx<'_>) -> ToolResult<String> {
    let conn = cx.reader()?;
    let today = day(cx.now());
    let n: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM records r WHERE {} AND r.local_day = ?1",
            cx.access.records("r")
        ),
        [&today],
        |r| r.get(0),
    )?;
    let mut s = format!("# Brief {today}\n\n{n} entries today.\n\n## New lessons\n");
    let mut st = conn.prepare(&format!(
        "SELECT id, rule, severity FROM lessons x WHERE status = 'active' AND {} AND created_at >= ?1 ORDER BY created_at DESC LIMIT 10",
        cx.access.derived("x")
    ))?;
    for r in st.query_map([cx.now() - 86_400_000], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (i, rule, sev) = r?;
        s.push_str(&format!("- [{sev}] {rule} [{i}]\n"));
    }
    s.push_str("\n## Open directions\n");
    let mut st = conn.prepare(&format!("SELECT id, statement FROM directions x WHERE status = 'open' AND {} ORDER BY strength DESC LIMIT 5", cx.access.derived("x")))?;
    for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (i, t) = r?;
        s.push_str(&format!("- {} [{i}]\n", cut(&t, 160)));
    }
    Ok(s)
}

/// `resources/read`: (MIME type, text).
pub fn read(cx: &Ctx<'_>, uri: &str) -> ToolResult<(&'static str, String)> {
    let md = "text/markdown";
    let text = if uri == "cortex://lessons" {
        lessons_md(cx)?
    } else if uri == "cortex://preferences" {
        prefs_md(cx)?
    } else if uri == "cortex://brief/today" {
        brief_md(cx)?
    } else if let Some(n) = uri.strip_prefix("cortex://project/") {
        project_md(cx, &percent_decode(n))?
    } else if let Some(n) = uri.strip_prefix("cortex://note/") {
        note_md(cx, n)?
    } else if let Some(n) = uri.strip_prefix("cortex://entry/") {
        entry_md(cx, n)?
    } else if let Some(n) = uri.strip_prefix("cortex://carry/") {
        return Ok(("text/plain", carry_block(cx, n)?));
    } else {
        return Err(ToolError::not_found(uri));
    };
    Ok((md, text))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Prompts (`prompts/list`).
#[must_use]
pub fn prompts() -> Vec<Value> {
    vec![
        json!({"name": "start_with_memory", "title": "Start with memory",
               "description": "Begin a task with the user's packed memory: lessons, preferences, decisions, dead ends.",
               "arguments": [{"name": "project", "description": "Project name", "required": false},
                             {"name": "task", "description": "The task", "required": false}]}),
        json!({"name": "review_against_lessons", "title": "Review against lessons",
               "description": "Check a plan or diff rule by rule against the user's lessons.",
               "arguments": [{"name": "diff_or_plan", "description": "The plan or diff", "required": true}]}),
        json!({"name": "wrap_up_session", "title": "Wrap up the session",
               "description": "Store decisions, corrections and open ideas of this session in CORTEX.",
               "arguments": [{"name": "summary", "description": "What happened", "required": false}]}),
        json!({"name": "continue_from", "title": "Continue from another AI",
               "description": "Pick up a conversation the user had with another AI: its source, the user's own last words, what is open, and the decisions and lessons behind it, each line with its reference.",
               "arguments": [{"name": "conversation", "description": "The conversation (conv_ id)", "required": true}]}),
    ]
}

/// Does a prompt read the record (needs approval)?
#[must_use]
pub fn prompt_reads(name: &str) -> bool {
    name != "wrap_up_session"
}

/// `prompts/get`.
pub fn prompt(cx: &Ctx<'_>, name: &str, args: &Value) -> ToolResult<Value> {
    let text = match name {
        "start_with_memory" => {
            let task = args.s("task").unwrap_or("the current task").to_string();
            let mut q = json!({"query": task, "budget_tokens": 2500});
            if let Some(p) = args.s("project") {
                q["project"] = json!(p);
            }
            let v = cx.env.recall().recall(cx, &q)?;
            format!(
                "{}\n\nUse the memory above. Follow every LESSON. Do not re-open DECISIONS unless I ask. Task: {task}",
                v["packed"].as_str().unwrap_or("")
            )
        }
        "review_against_lessons" => {
            let plan = args.s("diff_or_plan").ok_or_else(|| ToolError::invalid("/diff_or_plan", "diff_or_plan is required"))?;
            let conn = cx.reader()?;
            let ls = lessons(cx, &conn, plan, None, 1, 20)?;
            let rules: Vec<String> = ls
                .iter()
                .map(|l| format!("- [{}] {} [{}]", l["severity"].as_str().unwrap_or(""), l["rule"].as_str().unwrap_or(""), l["ref"].as_str().unwrap_or("")))
                .collect();
            format!(
                "Here are my lessons (rules I set after past mistakes):\n{}\n\nCheck the following plan or diff against them, rule by rule. For each rule say: follows, breaks (why), or does not apply.\n\n{plan}",
                if rules.is_empty() { "(none yet)".to_string() } else { rules.join("\n") }
            )
        }
        "continue_from" => {
            let conv = args.s("conversation").ok_or_else(|| {
                ToolError::invalid("/conversation", "conversation is required")
            })?;
            format!(
                "{}\n\nThis is where my conversation with another AI stopped. Continue it from here: take the open points and my last words as the current state, follow every LESSON, do not re-open DECISIONS unless I ask, and ask me when something is unclear instead of guessing.",
                carry_block(cx, conv)?
            )
        }
        "wrap_up_session" => format!(
            "Before we end: store every decision we made with `decide`, every correction I gave you with `correct`, and every open idea with `remember(kind: \"idea\")`. Do not store anything twice.{}",
            args.s("summary").map(|s| format!("\n\nSession summary: {s}")).unwrap_or_default()
        ),
        _ => return Err(ToolError::not_found(name)),
    };
    Ok(
        json!({"description": name, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}),
    )
}

/// Completions for prompt arguments and template names (07 §2.1): projects and spaces by prefix,
/// at most 20.
pub fn complete(cx: &Ctx<'_>, argument: &str, prefix: &str) -> ToolResult<Vec<String>> {
    let conn = cx.reader()?;
    let like = format!("{}%", prefix.replace('%', ""));
    let mut out: Vec<String> = Vec::new();
    match argument {
        "space" => {
            for id in &cx.access.read {
                if let Some(n) = cx.access.name(Some(id)) {
                    if n.to_lowercase().starts_with(&prefix.to_lowercase()) {
                        out.push(n);
                    }
                }
            }
            out.sort();
        }
        "conversation" | "conv" => {
            // the person's newest conversations, by id (titles are record content; this list
            // already sits behind the approval)
            out = cortex_core::recall::carry::suggestions(&conn, 20, cx.now())
                .map_err(ToolError::from)?
                .into_iter()
                .filter(|s| cx.access.can_read(s.space_id.as_deref()))
                .map(|s| s.id)
                .filter(|id| id.starts_with(prefix))
                .collect();
        }
        "project" | "name" => {
            let mut st = conn.prepare(
                "SELECT name FROM projects WHERE name LIKE ?1 ORDER BY last_active DESC LIMIT 20",
            )?;
            out = st
                .query_map([like], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
        }
        _ => {}
    }
    out.truncate(20);
    Ok(out)
}
