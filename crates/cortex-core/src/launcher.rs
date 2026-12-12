//! The global launcher `⌥Space` (02 §9; D-079): what an input means (search, `?` question, `+`
//! capture, `>` command, `save <url>`) and the mixed search behind it — notes, entries, people and
//! things, folders and commands, by score. The window, the shortcut and the actions are the app's
//! and the existing routes' (`/api/add`, `/api/ask`, `/api/reader/save`, `/api/seal`, plugin
//! commands); this is the part that must answer within 150 ms of a key press.

use crate::error::Result;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

/// What the input asks for (02 §9 "Modi nach Präfix").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "mode", content = "text", rename_all = "snake_case")]
pub enum Mode {
    /// Any text: search.
    Search(String),
    /// `? question`: a short answer from the record with sources.
    Ask(String),
    /// `+ text`: quick capture, sealed at once.
    Capture(String),
    /// `> command`.
    Command(String),
    /// `save https://…`: into the Reader.
    Save(String),
}

/// Read the prefix of an input.
#[must_use]
pub fn mode(input: &str) -> Mode {
    let t = input.trim_start();
    let rest = |p: usize| t[p..].trim().to_string();
    if t.starts_with('?') {
        Mode::Ask(rest(1))
    } else if t.starts_with('+') {
        Mode::Capture(rest(1))
    } else if t.starts_with('>') {
        Mode::Command(rest(1))
    } else if t.len() > 5 && t[..5].eq_ignore_ascii_case("save ") {
        Mode::Save(rest(5))
    } else {
        Mode::Search(t.trim().to_string())
    }
}

/// The built-in commands of the command palette that the launcher offers (`> …`).
pub const COMMANDS: &[(&str, &str)] = &[
    ("seal-now", "Seal now"),
    ("show-clock", "Show clock"),
    ("verify-ledger", "Verify ledger"),
    ("new-note", "New note"),
    ("open-today", "Open Today"),
    ("open-ledger", "Open Ledger"),
    ("open-inbox", "Open Inbox"),
    ("open-reader", "Open Reader"),
    ("open-plugins", "Open Plugins"),
    ("lock", "Lock CORTEX"),
];

/// One result line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `note`, `record`, `entity`, `folder`, `command`.
    pub kind: String,
    /// Object id or command id.
    pub id: String,
    /// The line.
    pub title: String,
    /// Second line (snippet, type, plugin).
    pub subtitle: String,
    /// 0..1, higher first.
    pub score: f64,
    /// Plugin of a plugin command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

fn title_score(title: &str, q: &str) -> f64 {
    let (t, q) = (title.to_lowercase(), q.to_lowercase());
    if t == q {
        1.0
    } else if t.starts_with(&q) {
        0.9
    } else if t
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with(&q))
    {
        0.8
    } else if t.contains(&q) {
        0.6
    } else {
        0.0
    }
}

/// Commands matching `q` (all of them for an empty `q`): the built-in ones and the plugins'
/// (`{plugin, plugin_name, id, title}` from the service).
#[must_use]
pub fn commands(q: &str, plugin_commands: &[Value]) -> Vec<Item> {
    let mut out: Vec<Item> = COMMANDS
        .iter()
        .map(|(id, title)| Item {
            kind: "command".into(),
            id: (*id).into(),
            title: (*title).into(),
            subtitle: "CORTEX".into(),
            score: 0.0,
            plugin: None,
        })
        .chain(plugin_commands.iter().filter_map(|c| {
            Some(Item {
                kind: "command".into(),
                id: c.get("id")?.as_str()?.into(),
                title: c.get("title")?.as_str()?.into(),
                subtitle: format!(
                    "Plugin · {}",
                    c.get("plugin_name").and_then(Value::as_str).unwrap_or("")
                ),
                score: 0.0,
                plugin: c.get("plugin").and_then(Value::as_str).map(str::to_string),
            })
        }))
        .filter_map(|mut i| {
            i.score = if q.is_empty() {
                0.5
            } else {
                title_score(&i.title, q)
            };
            (i.score > 0.0).then_some(i)
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.title.cmp(&b.title)));
    out
}

/// The mixed search of plain text: notes, entries, people and things, folders, commands.
#[allow(
    clippy::too_many_lines,
    reason = "one query per kind of result, in order"
)]
pub fn search(
    conn: &Connection,
    q: &str,
    plugin_commands: &[Value],
    limit: usize,
) -> Result<Vec<Item>> {
    let q = q.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let like = format!("%{}%", q.replace(['%', '_'], ""));
    let mut out = commands(q, plugin_commands);
    let mut st = conn.prepare_cached(
        "SELECT id, title, substr(body_md, 1, 120) FROM notes WHERE title LIKE ?1 ORDER BY updated_at DESC LIMIT 20",
    )?;
    for r in st.query_map([&like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (id, title, body) = r?;
        let score = title_score(&title, q).max(0.5) * 0.98;
        out.push(Item {
            kind: "note".into(),
            id,
            subtitle: body
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .to_string(),
            title,
            score,
            plugin: None,
        });
    }
    let mut st = conn.prepare_cached(
        "SELECT id, name, type FROM entities WHERE status = 'active' AND (name LIKE ?1 OR aliases LIKE ?1) ORDER BY mention_count DESC LIMIT 20",
    )?;
    for r in st.query_map([&like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (id, name, ty) = r?;
        let score = title_score(&name, q).max(0.4) * 0.95;
        out.push(Item {
            kind: "entity".into(),
            id,
            title: name,
            subtitle: ty,
            score,
            plugin: None,
        });
    }
    let mut st = conn.prepare_cached(
        "SELECT id, name, entry_count FROM folders WHERE merged_into IS NULL AND name LIKE ?1 ORDER BY entry_count DESC LIMIT 10",
    )?;
    for r in st.query_map([&like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (id, name, n) = r?;
        let score = title_score(&name, q).max(0.4) * 0.9;
        out.push(Item {
            kind: "folder".into(),
            id,
            title: name,
            subtitle: format!("Folder · {n} entries"),
            score,
            plugin: None,
        });
    }
    let fq = crate::search::fts_query(q);
    if !fq.is_empty() {
        let mut st = conn.prepare_cached(
            "SELECT r.id, snippet(fts_records, 0, '', '', '…', 14), bm25(fts_records), coalesce(c.title, '') \
               FROM fts_records JOIN records r ON r.num = fts_records.rowid \
               LEFT JOIN conversations c ON c.id = r.conversation_id \
              WHERE fts_records MATCH ?1 AND r.is_current = 1 AND r.hidden = 0 ORDER BY bm25(fts_records) LIMIT 20",
        )?;
        for (i, r) in st
            .query_map([&fq], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .enumerate()
        {
            let (id, snippet, _, title) = r?;
            // ranked by the index; the best entry comes just below an exact title
            let score = 0.75 - 0.02 * f64::from(u32::try_from(i).unwrap_or(20));
            out.push(Item {
                kind: "record".into(),
                id,
                title: snippet,
                subtitle: title,
                score,
                plugin: None,
            });
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(limit);
    Ok(out)
}

/// The answer of `GET /api/launcher?q=`: the mode, and for a search or a command the lines.
pub fn results(conn: &Connection, input: &str, plugin_commands: &[Value]) -> Result<Value> {
    let m = mode(input);
    let items = match &m {
        Mode::Search(q) => search(conn, q, plugin_commands, 12)?,
        Mode::Command(q) => {
            let mut c = commands(q, plugin_commands);
            c.truncate(12);
            c
        }
        _ => Vec::new(),
    };
    Ok(json!({"mode": m, "items": items}))
}

/// At most three sentences of an answer (02 §9: "Kurzantwort (≤ 3 Sätze)"); `[n]` markers right
/// after the third stop stay with it.
#[must_use]
pub fn short_answer(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut n = 0;
    for i in 0..chars.len() {
        if matches!(chars[i], '.' | '!' | '?') && chars.get(i + 1).is_none_or(|x| x.is_whitespace())
        {
            n += 1;
            if n == 3 {
                let mut end = i + 1;
                loop {
                    let mut j = end;
                    while chars.get(j) == Some(&' ') {
                        j += 1;
                    }
                    match (chars.get(j), (j..chars.len()).find(|&k| chars[k] == ']')) {
                        (Some('['), Some(k)) => end = k + 1,
                        _ => break,
                    }
                }
                return chars[..end].iter().collect::<String>().trim().to_string();
            }
        }
    }
    text.trim().to_string()
}

/// The answer with only the `[n]` markers of the passages shown; markers of others are dropped
/// with the space before them, and a list left empty ("passages: .") is closed cleanly.
#[must_use]
pub fn cite_only(text: &str, shown: &[usize]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (head, tail) = rest.split_at(open);
        let close = tail.find(']');
        let n = close.and_then(|c| tail[1..c].parse::<usize>().ok());
        if let (Some(c), Some(n)) = (close, n) {
            if shown.contains(&n) {
                out.push_str(head);
                out.push_str(&tail[..=c]);
            } else {
                out.push_str(head.trim_end_matches(' '));
            }
            rest = &tail[c + 1..];
        } else {
            out.push_str(head);
            out.push('[');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out.replace(": .", ".").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cites_only_what_the_window_shows() {
        assert_eq!(
            cite_only(
                "Closest passages in your record: [1] [2] [3] [4] [5].",
                &[1, 2, 3]
            ),
            "Closest passages in your record: [1] [2] [3]."
        );
        assert_eq!(
            cite_only("It stays private [4]. Yes [1].", &[1]),
            "It stays private. Yes [1]."
        );
        assert_eq!(cite_only("a [b] c", &[]), "a [b] c");
    }

    #[test]
    fn prefixes() {
        assert_eq!(
            mode("? what did I decide"),
            Mode::Ask("what did I decide".into())
        );
        assert_eq!(mode("+ idea"), Mode::Capture("idea".into()));
        assert_eq!(mode("> seal now"), Mode::Command("seal now".into()));
        assert_eq!(
            mode("save https://x.test/a"),
            Mode::Save("https://x.test/a".into())
        );
        assert_eq!(mode("atlas"), Mode::Search("atlas".into()));
        assert_eq!(mode("saved items"), Mode::Search("saved items".into()));
    }

    #[test]
    fn three_sentences_with_their_markers() {
        let a = "One [1]. Two. Three. [2] Four.";
        assert_eq!(short_answer(a), "One [1]. Two. Three. [2]");
        assert_eq!(short_answer("Only one"), "Only one");
        assert_eq!(short_answer("v1.2 is out. Yes."), "v1.2 is out. Yes.");
    }

    /// Critic 8A X11: "Open plugins" stood in lower case next to "Open Inbox".
    #[test]
    fn open_commands_name_the_page_in_capitals() {
        for (id, title) in COMMANDS {
            if let Some(page) = title.strip_prefix("Open ") {
                assert!(
                    page.chars().next().is_some_and(char::is_uppercase),
                    "{id}: {title}"
                );
            }
        }
        assert!(COMMANDS.contains(&("open-plugins", "Open Plugins")));
    }

    #[test]
    fn commands_match_by_word() {
        let c = commands(
            "seal",
            &[
                json!({"plugin": "com.x", "plugin_name": "X", "id": "x.run", "title": "Seal the digest"}),
            ],
        );
        assert_eq!(c[0].id, "seal-now");
        assert_eq!(c[1].plugin.as_deref(), Some("com.x"));
        assert!(commands("clock", &[]).iter().any(|i| i.id == "show-clock"));
    }
}
