//! Invented data for the phase-6 views of p6-b on a development record (debug builds only): one
//! coding session with about 120 file accesses (Code Swarm, Agent Ops), connected agents with their
//! calls (Constellation), one Council run with three scripted members (Pipeline), router scores
//! (the router window) and a live coding session that grows step by step (Code Swarm and Agent Ops
//! live). Nothing here is a model call. Every row is marked as a demo by its ids, slugs and source
//! (`demo-…`, `/demo/…`), not by its words: the views read as they would on a real record.
#![allow(
    clippy::too_many_lines,
    clippy::format_collect,
    clippy::case_sensitive_file_extension_comparisons,
    reason = "one invented session written out in order"
)]

use crate::council::views::Scripted;
use crate::council::{self, Member};
use crate::error::Result;
use crate::ingest::chunk::Tokens;
use crate::ingest::{store_batch, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

const CWD: &str = "/Users/lena/code/atlas-web";

fn files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("src/main.tsx", "import { App } from './app'\nimport './styles/base.css'\n"),
        ("src/app.tsx", "import { Map } from './views/Map'\nimport { List } from './views/List'\nimport { useStore } from './lib/store'\n"),
        ("src/lib/api.ts", "import { format } from './format'\n"),
        ("src/lib/store.ts", "import { getPlaces } from './api'\n"),
        ("src/lib/format.ts", "export const format = (n: number) => n.toFixed(1)\n"),
        ("src/views/Map.tsx", "import { useStore } from '../lib/store'\nimport { Pin } from './Pin'\n"),
        ("src/views/Pin.tsx", "import { format } from '../lib/format'\n"),
        ("src/views/List.tsx", "import { useStore } from '../lib/store'\nimport { Detail } from './Detail'\n"),
        ("src/views/Detail.tsx", "import { getPlaces } from '../lib/api'\n"),
        ("src/views/Search.tsx", "import { useStore } from '../lib/store'\n"),
        ("server/src/main.rs", "mod db;\nmod routes;\nuse crate::routes::places;\n"),
        ("server/src/db.rs", "use crate::routes::users;\n"),
        ("server/src/routes/mod.rs", "pub mod places;\npub mod users;\n"),
        ("server/src/routes/places.rs", "use crate::db;\n"),
        ("server/src/routes/users.rs", "use crate::db;\n"),
        ("server/tests/places.rs", ""),
        ("scripts/seed.py", "from app.models import Place\n"),
        ("app/models.py", "import app.util.geo\n"),
        ("app/util/geo.py", ""),
        ("README.md", ""),
    ]
}

/// The coding session (Code Swarm, Agent Ops). Returns the conversation id.
pub fn coding_session(conn: &Connection, ledger: &Ledger<'_>) -> Result<String> {
    let now = ledger.clock.now_ms();
    let start = now - 50 * 60_000;
    let fs = files();
    let mut rows: Vec<(String, String, Option<String>)> = vec![(
        "user".into(),
        "the map should load the places from the server and show them as pins".into(),
        None,
    )];
    let mut k = 0usize;
    for round in 0..4 {
        for (i, (p, body)) in fs.iter().enumerate() {
            if (i + round) % 3 == 2 {
                continue;
            }
            let abs = format!("{CWD}/{p}");
            rows.push(("tool".into(), format!("Read: {abs}"), Some("Read".into())));
            let numbered: String = body
                .lines()
                .enumerate()
                .map(|(n, l)| format!("{:>6}→{l}\n", n + 1))
                .collect();
            rows.push((
                "out".into(),
                format!("{numbered}{:>6}→// …\n", body.lines().count() + 1),
                None,
            ));
            k += 1;
            if k.is_multiple_of(4) && !p.ends_with(".md") {
                rows.push((
                    "assistant".into(),
                    format!("{p} needs the new place type"),
                    None,
                ));
                rows.push((
                    "tool".into(),
                    format!("Edit: {abs}\nexport type Place = {{ id: string; name: string }}\n"),
                    Some("Edit".into()),
                ));
                rows.push(("out".into(), "ok".into(), None));
            }
        }
        let checks: &[(&str, bool)] = match round {
            0 => &[("npm install leaflet", true), ("npx tsc --noEmit", false)],
            1 => &[("cargo test -p server", false), ("npx tsc --noEmit", true)],
            2 => &[
                ("cargo test -p server", true),
                ("npx eslint src", true),
                ("git commit -m 'places on the map'", true),
            ],
            _ => &[
                ("npm run build", true),
                ("cargo clippy -- -D warnings", true),
            ],
        };
        for (cmd, ok) in checks {
            rows.push(("tool".into(), format!("Bash: {cmd}"), Some("Bash".into())));
            rows.push((
                if *ok { "out" } else { "err" }.into(),
                if *ok {
                    "done".into()
                } else {
                    format!("{cmd}: 2 errors")
                },
                None,
            ));
        }
    }
    rows.push((
        "tool".into(),
        format!("Write: {CWD}/src/views/Cluster.tsx\nimport {{ Pin }} from './Pin'\nexport function Cluster() {{ return null }}\n"),
        Some("Write".into()),
    ));
    rows.push(("out".into(), "File created".into(), None));
    rows.push(("tool".into(), "TodoWrite: {\"todos\":[{\"content\":\"pins\",\"status\":\"completed\"},{\"content\":\"cluster\",\"status\":\"completed\"},{\"content\":\"search\",\"status\":\"pending\"}]}".into(), Some("TodoWrite".into())));
    let step = (now - start) / i64::try_from(rows.len()).unwrap_or(1);
    let messages: Vec<NormMessage> = rows
        .iter()
        .enumerate()
        .map(|(i, (who, text, tool))| {
            let (speaker, author, name, kind) = match who.as_str() {
                "user" => ("user", "human", None, None),
                "assistant" => (
                    "assistant",
                    "machine",
                    Some("claude-demo".to_string()),
                    None,
                ),
                "out" => (
                    "machine",
                    "machine",
                    Some("tool_result".to_string()),
                    Some("log"),
                ),
                "err" => (
                    "machine",
                    "machine",
                    Some("tool_result".to_string()),
                    Some("error"),
                ),
                _ => ("machine", "machine", tool.clone(), Some("log")),
            };
            NormMessage {
                external_id: format!("demo-swarm-{i:04}"),
                speaker: speaker.into(),
                author: author.into(),
                display_name: name,
                claimed_at_ms: Some(start + i64::try_from(i).unwrap_or(0) * step),
                text: text.clone(),
                kind_hint: kind.map(str::to_string),
                meta: tool
                    .as_ref()
                    .map_or_else(|| json!({}), |t| json!({"tool": t})),
                ..NormMessage::default()
            }
        })
        .collect();
    let source = crate::record::ensure_source(
        conn,
        "claude_code",
        "Claude Code",
        Some("/demo/.claude/projects"),
        now,
    )?;
    let session = NormConversation {
        external_id: "demo-swarm-session".into(),
        title: Some("places on the map".into()),
        project_path: Some(CWD.into()),
        ..NormConversation::default()
    };
    let stats = store_batch(
        conn,
        ledger,
        &source,
        "claude_code",
        "claude_code",
        &session,
        &messages,
        Capture::Live,
    )?;
    let _ = stats;
    // a dead end that names one of the files: its card carries the mark (14 §1, test 7)
    conn.execute(
        "INSERT OR IGNORE INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by)
         VALUES ('dead_DEMO0000000000000000000001', 'Keeping the search query in store.ts as one global value',
                 'Every view drew again on each key press; the query moved into the list view.', 1, ?1, ?1, 'demo')",
        [now],
    )?;
    // stored now or by an earlier seed: the session of its first message
    let id: String = conn.query_row(
        "SELECT id FROM conversations WHERE external_id = 'demo-swarm-session'",
        [],
        |r| r.get(0),
    )?;
    crate::codeswarm::swarm::refresh(conn, &id)?;
    Ok(id)
}

/// Connected agents and their calls of the last hour (Constellation).
pub fn agents(conn: &Connection, now: i64) -> Result<usize> {
    let clients = [
        (
            "agt_DEMO0000000000000000000001",
            "demo-claude-code",
            "Claude Code",
            "mcp",
            "cloud",
            0,
        ),
        (
            "agt_DEMO0000000000000000000002",
            "demo-chatgpt",
            "ChatGPT",
            "proxy",
            "cloud",
            120_000,
        ),
        (
            "agt_DEMO0000000000000000000003",
            "demo-gemini",
            "Gemini",
            "cli",
            "cloud",
            3_600_000 * 5,
        ),
        (
            "agt_DEMO0000000000000000000004",
            "demo-cursor",
            "Cursor",
            "mcp",
            "cloud",
            240_000,
        ),
        (
            "agt_DEMO0000000000000000000005",
            "demo-local",
            "Local model",
            "proxy",
            "local",
            7_200_000 * 12,
        ),
    ];
    for (id, slug, name, kind, loc, ago) in clients {
        conn.execute(
            // not OR REPLACE: a replaced row would cut its calls loose (client_id ON DELETE SET NULL)
            "INSERT INTO agent_clients(id, slug, display_name, kind, locality, approval, first_seen, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, 'approved', ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET last_seen = excluded.last_seen",
            params![id, slug, name, kind, loc, now - 86_400_000, now - ago],
        )?;
    }
    let have: i64 = conn.query_row(
        "SELECT count(*) FROM tool_calls WHERE client_id = ?1",
        [clients[0].0],
        |r| r.get(0),
    )?;
    if have > 0 {
        return Ok(0);
    }
    let tools = [
        "recall",
        "lessons_for",
        "search",
        "get_note",
        "remember",
        "recall",
    ];
    let mut n = 0;
    for i in 0..48i64 {
        let client = clients[usize::try_from(i % 4).unwrap_or(0)].0;
        let status = if i >= 46 {
            "running"
        } else if i % 11 == 0 {
            "error"
        } else {
            "ok"
        };
        conn.execute(
            "INSERT INTO tool_calls(client_id, surface, tool, status, latency_ms, recall_id, created_at)
             VALUES (?1, 'mcp', ?2, ?3, ?4, ?5, ?6)",
            params![
                client,
                tools[usize::try_from(i % 6).unwrap_or(0)],
                status,
                40 + (i * 37) % 260,
                (status == "ok" && i % 2 == 0).then(|| format!("rcl_demo{i}")),
                if status == "running" {
                    now - (48 - i) * 1_500
                } else {
                    now - 3_600_000 + i * 72_000
                }
            ],
        )?;
        n += 1;
    }
    Ok(n)
}

/// One Council run with three scripted members (Pipeline). `pause_ms`: each member waits this
/// long per answer, so the run takes the time a real one would (0 in tests).
pub fn council_run(
    conn: &Connection,
    clock: &dyn crate::clock::Clock,
    tokens: &dyn Tokens,
    pause_ms: u64,
) -> Result<String> {
    let mut a = Scripted::new("claude", false, "Keep SQLite with a sync log: every device appends its changes and merges by time. The log stays small, 12*30 = 360 entries a month.");
    a.parts = vec![
        "Which store keeps working offline?".into(),
        "How do two devices merge their changes?".into(),
        "What does a month of changes cost in space?".into(),
    ];
    a.pause_ms = pause_ms;
    // one answer per sub-question (critic 6A round 2: one answer to three questions read as a bug)
    let per = |offline: &str, merge: &str, month: &str| -> Vec<(String, String)> {
        vec![
            ("offline".into(), offline.into()),
            ("merge".into(), merge.into()),
            ("a month".into(), month.into()),
        ]
    };
    a.answers = per(
        "SQLite on the device: it needs no connection, every read and write stays on the device.",
        "Each device appends its changes to a sync log; the devices merge the logs by time stamp.",
        "About 12 changes a day for 30 days: 12*30 = 360 log entries, well under 1 MB.",
    );
    let mut b = Scripted::new(
        "gpt",
        false,
        "Use a server database and cache on the device. A month is 12*30 = 340 entries.",
    );
    b.answers = per(
        "Keep a server database and a cache on the device; the cache works while offline.",
        "The server decides: the last write it receives wins.",
        "A month is 12*30 = 340 entries on the server.",
    );
    b.rejects = vec![("claude".into(), "a server is not needed offline".into())];
    b.pause_ms = pause_ms;
    let mut c = Scripted::new(
        "qwen",
        true,
        "SQLite on every device with an append-only change log; merge by time stamp.",
    );
    c.answers = per(
        "SQLite on every device keeps working without a connection.",
        "An append-only change log on each device, merged by time stamp.",
        "12 changes a day: 12*30 = 360 entries a month.",
    );
    c.pause_ms = pause_ms;
    let members: Vec<&dyn Member> = vec![&a, &b, &c];
    let abort = std::sync::atomic::AtomicBool::new(false);
    let env = council::Env {
        conn,
        clock,
        tokens,
        abort: &abort,
    };
    let mut req = council::Request::new(
        "Which database fits the sync feature, and how do devices merge?",
        "mcp:demo-claude-code",
    );
    req.decompose = Some(true);
    let ran = council::run(&env, &req, &members)?;
    Ok(ran.run_id)
}

/// Scores per model × task kind for the router window (13 §1.3): some cells above 20
/// observations, some below ("too few"). Invented, on a development record only.
pub fn router_scores(conn: &Connection, now: i64) -> Result<usize> {
    let cells: [(&str, &str, i64, i64); 14] = [
        ("claude", "code", 46, 33),
        ("gpt", "code", 41, 24),
        ("qwen", "code", 23, 9),
        ("claude", "debugging", 28, 19),
        ("gpt", "debugging", 25, 14),
        ("qwen", "debugging", 7, 3),
        ("claude", "writing", 31, 18),
        ("gpt", "writing", 34, 23),
        ("qwen", "writing", 12, 5),
        ("claude", "research", 22, 13),
        ("gpt", "research", 16, 10),
        ("claude", "planning", 9, 6),
        ("gpt", "planning", 11, 5),
        ("qwen", "data", 4, 2),
    ];
    let have: i64 = conn.query_row("SELECT count(*) FROM model_scores", [], |r| r.get(0))?;
    if have > 0 {
        return Ok(0);
    }
    for (model, kind, trials, wins) in cells {
        for i in 0..trials {
            council::router::observe(conn, model, kind, if i < wins { 1.0 } else { 0.0 }, now)?;
        }
    }
    Ok(cells.len())
}

/// The live coding session (Code Swarm and Agent Ops live, 14 tests 4 and 10): each call adds
/// the next part of the session, stamped now, through the live import. Returns the session and
/// whether more parts follow.
pub fn live_step(conn: &Connection, ledger: &Ledger<'_>, step: usize) -> Result<Value> {
    const LIVE: &str = "/Users/lena/code/atlas-web";
    let parts: Vec<Vec<(&str, String, Option<&str>)>> = vec![
        vec![
            ("user", "add a search box above the list of places".into(), None),
            ("tool", format!("Read: {LIVE}/src/views/List.tsx"), Some("Read")),
            ("out", "     1→import { useStore } from '../lib/store'\n     2→import { Detail } from './Detail'\n".into(), None),
        ],
        vec![
            ("tool", format!("Read: {LIVE}/src/lib/store.ts"), Some("Read")),
            ("out", "     1→import { getPlaces } from './api'\n".into(), None),
            ("assistant", "the store needs a query field first".into(), None),
        ],
        vec![
            ("tool", format!("Edit: {LIVE}/src/lib/store.ts\nquery: string\nsetQuery: (q: string) => void\n"), Some("Edit")),
            ("out", "ok".into(), None),
        ],
        vec![
            ("tool", format!("Write: {LIVE}/src/views/SearchBox.tsx\nimport {{ useStore }} from '../lib/store'\nexport function SearchBox() {{ return null }}\n"), Some("Write")),
            ("out", "File created".into(), None),
        ],
        vec![
            ("tool", "Bash: npx vitest run src/views".into(), Some("Bash")),
            ("err", "npx vitest run src/views: 1 failed".into(), None),
        ],
        vec![
            ("tool", format!("Edit: {LIVE}/src/views/List.tsx\nimport {{ SearchBox }} from './SearchBox'\n"), Some("Edit")),
            ("out", "ok".into(), None),
            ("tool", "Bash: npx vitest run src/views/List.test.tsx".into(), Some("Bash")),
            ("out", "1 passed".into(), None),
        ],
        vec![
            ("tool", "Bash: npx tsc --noEmit".into(), Some("Bash")),
            ("out", "done".into(), None),
            ("tool", "Bash: git commit -m 'search box above the list'".into(), Some("Bash")),
            ("out", "done".into(), None),
        ],
    ];
    let step = step.min(parts.len() - 1);
    let now = ledger.clock.now_ms();
    // step 0 starts a new live session (a film can be made again); later steps go to the newest one
    let have: i64 = conn.query_row(
        "SELECT count(*) FROM conversations WHERE external_id LIKE 'demo-live-session-%'",
        [],
        |r| r.get(0),
    )?;
    let round = if step == 0 { have } else { (have - 1).max(0) };
    let ext = format!("demo-live-session-{round}");
    let mut before = 0usize;
    for p in &parts[..step] {
        before += p.len();
    }
    let messages: Vec<NormMessage> = parts[step]
        .iter()
        .enumerate()
        .map(|(i, (who, text, tool))| {
            let (speaker, author, name, kind) = match *who {
                "user" => ("user", "human", None, None),
                "assistant" => (
                    "assistant",
                    "machine",
                    Some("claude-demo".to_string()),
                    None,
                ),
                "out" => (
                    "machine",
                    "machine",
                    Some("tool_result".to_string()),
                    Some("log"),
                ),
                "err" => (
                    "machine",
                    "machine",
                    Some("tool_result".to_string()),
                    Some("error"),
                ),
                _ => ("machine", "machine", tool.map(str::to_string), Some("log")),
            };
            NormMessage {
                external_id: format!("demo-live-{round}-{:04}", before + i),
                speaker: speaker.into(),
                author: author.into(),
                display_name: name,
                // the part's messages a little apart, the last one now
                claimed_at_ms: Some(
                    now - (i64::try_from(parts[step].len()).unwrap_or(1)
                        - 1
                        - i64::try_from(i).unwrap_or(0))
                        * 700,
                ),
                text: text.clone(),
                kind_hint: kind.map(str::to_string),
                meta: tool.map_or_else(|| json!({}), |t| json!({"tool": t})),
                ..NormMessage::default()
            }
        })
        .collect();
    let source = crate::record::ensure_source(
        conn,
        "claude_code",
        "Claude Code",
        Some("/demo/.claude/projects"),
        now,
    )?;
    let session = NormConversation {
        external_id: ext.clone(),
        title: Some("search box above the list".into()),
        project_path: Some(LIVE.into()),
        ..NormConversation::default()
    };
    let stats = store_batch(
        conn,
        ledger,
        &source,
        "claude_code",
        "claude_code",
        &session,
        &messages,
        Capture::Live,
    )?;
    let id: String = conn.query_row(
        "SELECT id FROM conversations WHERE external_id = ?1",
        [&ext],
        |r| r.get(0),
    )?;
    crate::codeswarm::swarm::refresh(conn, &id)?;
    Ok(
        json!({"session": id, "step": step, "added": stats.ids.len(), "ids": stats.ids, "more": step + 1 < parts.len()}),
    )
}

/// The session and the agents, in one write transaction. The Council run goes on the writer
/// outside it ([`council_run`]: the recall keeps its log in its own transaction).
pub fn seed(conn: &Connection, ledger: &Ledger<'_>) -> Result<Value> {
    let session = coding_session(conn, ledger)?;
    let calls = agents(conn, ledger.clock.now_ms())?;
    let scores = router_scores(conn, ledger.clock.now_ms())?;
    Ok(json!({"session": session, "calls": calls, "router_cells": scores}))
}
