//! Carry over (spec 25): a conversation taken to another AI as a block where every line has a
//! source. It is a recall mode, not a feature of its own: [`super::RecallMode::CarryOver`] with
//! [`super::RecallRequest::source_conversation`], answered by the same engine, mask, packer, log
//! and second check as every recall. No language model anywhere on the path (05 §18.1).
//!
//! What only this mode has, before the usual sections (§3):
//!
//! - `FROM` — the source (`Claude Code`, `ChatGPT` …), the conversation's title and the time of its last
//!   message;
//! - `LAST WORDS` — verbatim, only records with `author = human`: the person's first message and the
//!   last [`LAST_N`], cut to the budget, each with its ref; a `<cortex_memory>` block that came back
//!   inside such a message is cut out (the echo rule, §6);
//! - `OPEN` — directions with status `open` of this conversation or its project.
//!
//! Then DECISIONS, DEAD ENDS, LESSONS, PREFERENCES and CONTEXT, narrowed to the conversation and its
//! project the way the brief narrows them. A conversation that is not resting yet carries the line
//! [`NOT_PROCESSED`]. The conversation is never guessed: the caller names it; [`suggestions`] is
//! the list a person chooses from.

use super::index::{brief, Index, Mandatory, Pick};
use super::mask::Mask;
use super::query::Understood;
use super::Hidden;
use crate::error::{Error, Result};
use crate::jobs;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// Standard budget of a carry over (spec 25 §2).
pub const BUDGET: u32 = 2_500;
/// How many of the person's last messages are quoted (§3, standard 4).
pub const LAST_N: usize = 4;
/// How many conversations the list of suggestions shows (§5).
pub const SUGGESTIONS: usize = 5;
/// The line above the block of a conversation that is not resting yet (§3).
pub const NOT_PROCESSED: &str =
    "not yet processed \u{2013} the last part is quoted, not summarised";
/// `recall_log.tool` of a carry over (§2).
pub const TOOL: &str = "carry_over";
/// Section header FROM.
pub const H_FROM: &str = "FROM:";
/// Section header LAST WORDS.
pub const H_LAST: &str = "LAST WORDS (verbatim, the person's own messages):";
/// Section header OPEN.
pub const H_OPEN: &str = "OPEN (not settled yet):";
/// Share of the budget LAST WORDS may take at most.
pub const LAST_SHARE: f64 = 0.45;
/// Share of the budget OPEN may take at most.
pub const OPEN_SHARE: f64 = 0.15;
/// Sources whose AI can fetch the block itself over MCP and write its own wrap-up (§4).
pub const MCP_SOURCES: [&str; 6] = [
    "claude_code",
    "codex_cli",
    "gemini_cli",
    "cursor",
    "windsurf",
    "antigravity",
];

/// The conversation a carry over is about.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Conv {
    /// `conv_…`
    pub id: String,
    /// Title, if it has one.
    pub title: Option<String>,
    /// The source's name for people (`Claude Code`, `ChatGPT`).
    pub source: String,
    /// `sources.kind`.
    pub source_kind: String,
    /// Project.
    pub project_id: Option<String>,
    /// Space.
    pub space_id: Option<String>,
    /// 10 minutes quiet or `SessionEnd` (05 §1.2).
    pub resting: bool,
    /// Marked "Not mine".
    pub not_mine: bool,
    /// A sub-agent's transcript (Claude Code `subagents/`).
    pub sub_agent: bool,
    /// Last message, ms.
    pub last_at: i64,
}

/// How long a conversation must be quiet to rest (05 §1.2: 10 minutes, or `SessionEnd`).
pub const REST_MS: i64 = 10 * 60_000;

/// Load a conversation by its full id; `now` decides whether it rests (`resting` is set by
/// `SessionEnd`; 10 quiet minutes count the same, as for the pipeline's steps).
pub fn conversation(conn: &Connection, id: &str, now: i64) -> Result<Option<Conv>> {
    Ok(conn
        .query_row(
            "SELECT c.id, c.title, coalesce(k.label, s.kind), s.kind, c.project_id, c.space_id, \
                    (c.resting = 1 OR c.ended_at <= ?2), \
                    c.not_mine, json_extract(c.meta, '$.parent_session') IS NOT NULL, c.ended_at \
               FROM conversations c JOIN sources s ON s.id = c.source_id \
               LEFT JOIN source_kinds k ON k.kind = s.kind WHERE c.id = ?1",
            params![id, now - REST_MS],
            |r| {
                Ok(Conv {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    source: r.get(2)?,
                    source_kind: r.get(3)?,
                    project_id: r.get(4)?,
                    space_id: r.get(5)?,
                    resting: r.get::<_, i64>(6)? == 1,
                    not_mine: r.get::<_, i64>(7)? == 1,
                    sub_agent: r.get(8)?,
                    last_at: r.get(9)?,
                })
            },
        )
        .optional()?)
}

/// One quoted message of the person.
#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    /// `rec_…`
    pub id: String,
    /// The person's words (echoed blocks cut out).
    pub text: String,
    /// When, ms.
    pub at: i64,
}

/// An open direction.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenDir {
    /// `dir_…`
    pub id: String,
    /// `hypothesis`, `idea`, `question`, `plan`.
    pub kind: String,
    /// The statement.
    pub statement: String,
    /// When it was said (its first entry's claimed or sealed time), ms.
    pub since: i64,
}

/// What only a carry over has (spec 25 §3); the packer writes it before the usual sections.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// The conversation.
    pub conv: Conv,
    /// The person's first message.
    pub first: Option<Quote>,
    /// The person's last messages, oldest first (without the first one).
    pub last: Vec<Quote>,
    /// Open directions.
    pub open: Vec<OpenDir>,
}

/// Why a conversation cannot be carried over for this client: `Some(hidden)` with the count of what
/// was left out. `None`: it may be read.
pub fn withheld(conn: &Connection, mask: &Mask, conv: &Conv) -> Result<Option<Hidden>> {
    let total = |cond: &str, args: Vec<Sql>| -> Result<i64> {
        let mut all = vec![Sql::Text(conv.id.clone())];
        all.extend(args);
        Ok(conn.query_row(
            &format!(
                "SELECT count(*) FROM records r WHERE r.conversation_id = ? AND r.branch = 'active' AND {cond}"
            ),
            params_from_iter(all.iter()),
            |r| r.get(0),
        )?)
    };
    let (vis, vargs) = mask.record_sql("r");
    let visible = total(&vis, vargs)?;
    let space_ok =
        mask.space_ok(conv.space_id.as_deref()) && !mask.sealed_out(None, conv.space_id.as_deref());
    if !conv.not_mine && space_ok && visible > 0 {
        return Ok(None);
    }
    let denied = match mask.denied_sql("r") {
        Some((cond, args)) => total(&cond, args)?,
        None => 0,
    };
    let all: i64 = conn.query_row(
        "SELECT count(*) FROM records WHERE conversation_id = ?1 AND branch = 'active'",
        [&conv.id],
        |r| r.get(0),
    )?;
    let count = if space_ok { denied } else { all.max(denied) };
    Ok(Some(Hidden {
        count: u64::try_from(count.max(1)).unwrap_or(1),
        reason: if conv.not_mine {
            "not_mine".into()
        } else {
            "space_not_allowed".into()
        },
    }))
}

/// The person's messages of the conversation the mask lets through: the first and the last
/// [`LAST_N`] that still say something once echoed blocks are cut out.
fn quotes(conn: &Connection, mask: &Mask, conv: &Conv) -> Result<(Option<Quote>, Vec<Quote>)> {
    let (cond, args) = mask.record_sql("r");
    let read = |order: &str, limit: usize| -> Result<Vec<Quote>> {
        let mut all = vec![Sql::Text(conv.id.clone())];
        all.extend(args.clone());
        let mut st = conn.prepare(&format!(
            "SELECT r.id, r.text, r.created_at FROM records r \
              WHERE r.conversation_id = ? AND r.author = 'human' AND r.speaker = 'user' AND r.branch = 'active' \
                AND {cond} ORDER BY r.position {order}, r.num {order} LIMIT {limit}"
        ))?;
        let rows = st.query_map(params_from_iter(all.iter()), |r| {
            Ok(Quote {
                id: r.get(0)?,
                text: r.get(1)?,
                at: r.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for q in rows {
            let mut q = q?;
            q.text = crate::echo::without(&q.text);
            if !q.text.trim().is_empty() {
                out.push(q);
            }
        }
        Ok(out)
    };
    let first = read("ASC", 4)?.into_iter().next();
    let mut last = read("DESC", LAST_N + 4)?;
    last.retain(|q| first.as_ref().is_none_or(|f| f.id != q.id));
    last.truncate(LAST_N);
    last.reverse();
    Ok((first, last))
}

/// id, kind, statement, noted at, space, said at.
type OpenRow = (String, String, String, i64, Option<String>, i64);

/// Open directions of the conversation (evidence in it) or of its project, visible to the mask.
fn open_directions(conn: &Connection, mask: &Mask, conv: &Conv) -> Result<Vec<OpenDir>> {
    let mut st = conn.prepare_cached(
        // "since" is the day it was said (critic round 3: the day it was processed): the claimed or
        // sealed time of its first entry, else the earliest entry it rests on, else when it was noted
        "SELECT d.id, d.kind, d.statement, d.created_at, d.space_id, \
                coalesce((SELECT coalesce(r.claimed_at, r.created_at) FROM records r WHERE r.id = d.first_record_id), \
                         (SELECT min(coalesce(r.claimed_at, r.created_at)) FROM provenance p JOIN records r ON r.id = p.record_id \
                           WHERE p.object_type = 'direction' AND p.object_id = d.id), \
                         d.created_at) \
           FROM directions d \
          WHERE d.status = 'open' AND ((?2 IS NOT NULL AND d.project_id = ?2) \
             OR EXISTS (SELECT 1 FROM provenance p JOIN records r ON r.id = p.record_id \
                         WHERE p.object_type = 'direction' AND p.object_id = d.id AND r.conversation_id = ?1) \
             OR d.first_record_id IN (SELECT id FROM records WHERE conversation_id = ?1)) \
          ORDER BY d.strength DESC, d.created_at DESC LIMIT 12",
    )?;
    let rows: Vec<OpenRow> = st
        .query_map(params![conv.id, conv.project_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, kind, statement, noted, space, since) in rows {
        // time travel goes by when CORTEX knew it
        if mask.as_of.is_some_and(|t| noted > t) {
            continue;
        }
        if mask.object_visible(conn, "direction", &id, space.as_deref())? {
            out.push(OpenDir {
                id,
                kind,
                statement,
                since,
            });
        }
    }
    Ok(out)
}

/// FROM, LAST WORDS and OPEN of a conversation the mask lets through.
pub fn head(conn: &Connection, mask: &Mask, conv: &Conv) -> Result<Head> {
    let (first, last) = quotes(conn, mask, conv)?;
    Ok(Head {
        conv: conv.clone(),
        first,
        last,
        open: open_directions(conn, mask, conv)?,
    })
}

/// Objects of `object_type` with evidence in the conversation.
fn from_conversation(conn: &Connection, object_type: &str, conv: &str) -> Result<HashSet<String>> {
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT p.object_id FROM provenance p JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = ?1 AND r.conversation_id = ?2",
    )?;
    let rows = st.query_map([object_type, conv], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The usual sections, narrowed to the conversation and its project (spec 25 §3 "as in the
/// brief"): the brief's lessons, decisions and project statements (WHERE IT STANDS only; OPEN is the
/// mode's own section), plus what has evidence in the conversation, the project's dead ends and
/// preferences, and the strong global preferences every conversation stands under.
pub fn mandatory(
    conn: &Connection,
    ix: &Arc<Index>,
    q: &Understood,
    mask: &Mask,
    conv: &Conv,
    now: i64,
) -> Result<Mandatory> {
    let mut m = brief(conn, ix, q, mask, now, mask.as_of)?;
    m.brief.retain(|s| s.section == "WHERE IT STANDS");
    let as_of_ok = |t: i64| mask.as_of.is_none_or(|a| t <= a);
    let sealed_out = |sealed: bool| sealed && mask.seal != super::mask::SealRule::None;
    let project = conv.project_id.as_ref();
    // lessons with evidence in the conversation (the brief's are already in)
    let own = from_conversation(conn, "lesson", &conv.id)?;
    let have: HashSet<usize> = m.lessons.iter().map(|p| p.i).collect();
    for (i, l) in ix.lessons.iter().enumerate() {
        if have.contains(&i) || !own.contains(&l.id) || sealed_out(l.sealed) {
            continue;
        }
        if as_of_ok(l.created_at)
            && mask.space_ok(l.space_id.as_deref())
            && mask.evidence_ok(&l.evidence)
        {
            m.lessons.push(Pick {
                i,
                score: 0.9,
                must: l.severity == "critical",
            });
        }
    }
    m.lessons
        .sort_by(|a, b| b.must.cmp(&a.must).then(b.score.total_cmp(&a.score)));
    // decisions: the project's (from the brief) and those of the conversation
    let own = from_conversation(conn, "decision", &conv.id)?;
    let have: HashSet<usize> = m.decisions.iter().map(|p| p.i).collect();
    for (i, d) in ix.decisions.iter().enumerate() {
        let of_project =
            project.is_some() && d.scope == "project" && d.scope_id.as_ref() == project;
        if have.contains(&i) || !(own.contains(&d.id) || of_project) || sealed_out(d.sealed) {
            continue;
        }
        if as_of_ok(d.created_at)
            && mask.space_ok(d.space.as_deref())
            && mask.evidence_ok(&d.evidence)
        {
            m.decisions.push(Pick {
                i,
                score: d.decided_at as f64,
                must: false,
            });
        }
    }
    m.decisions.sort_by(|a, b| b.score.total_cmp(&a.score));
    // dead ends of the conversation or the project
    let own = from_conversation(conn, "dead_end", &conv.id)?;
    for (i, d) in ix.dead_ends.iter().enumerate() {
        let of_project = project.is_some() && d.project_id.as_ref() == project;
        if !(own.contains(&d.id) || of_project) || sealed_out(d.sealed) {
            continue;
        }
        if as_of_ok(d.created_at)
            && mask.space_ok(d.space_id.as_deref())
            && mask.evidence_ok(&d.evidence)
        {
            m.dead_ends.push(Pick {
                i,
                score: d.date as f64,
                must: false,
            });
        }
    }
    m.dead_ends.sort_by(|a, b| b.score.total_cmp(&a.score));
    m.dead_ends.truncate(super::index::MAX_DEAD_ENDS);
    // preferences: of the conversation, of its project or space, and the strong global ones
    let own = from_conversation(conn, "preference", &conv.id)?;
    for (i, p) in ix.prefs.iter().enumerate() {
        let scoped = match p.scope.as_str() {
            "project" => project.is_some() && p.scope_id.as_ref() == project,
            "space" => conv.space_id.is_some() && p.scope_id == conv.space_id,
            _ => p.strength >= 0.6,
        };
        if !(own.contains(&p.id) || scoped) || sealed_out(p.sealed) {
            continue;
        }
        if as_of_ok(p.created_at)
            && mask.space_ok(p.space.as_deref())
            && mask.evidence_ok(&p.evidence)
        {
            m.prefs.push(Pick {
                i,
                score: if own.contains(&p.id) { 1.0 } else { p.strength },
                must: false,
            });
        }
    }
    m.prefs.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(m)
}

/// One conversation of the list a person chooses from (§5).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    /// `conv_…`
    pub id: String,
    /// Title (or the start of the person's first message).
    pub title: String,
    /// Source name.
    pub source: String,
    /// `sources.kind`.
    pub source_kind: String,
    /// The person's last message, ms.
    pub last_human_at: i64,
    /// Not processed yet.
    pub resting: bool,
    /// The source can fetch the block itself (MCP).
    pub mcp: bool,
    /// The conversation's space.
    pub space_id: Option<String>,
}

/// A conversation's title as people read it. Importers keep the first 80 (the demo corpus 60)
/// characters of the first message as the title, often inside a word ("… so the deliverable stays
/// simpl"). When the title is the start of a longer `first` message, or longer than `max` characters,
/// it ends at the last whole word with "…" (critic round 2: a title cut inside a word, no ellipsis).
pub fn shown_title(title: &str, first: Option<&str>, max: usize) -> String {
    let t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut_from_first = first.is_some_and(|f| {
        let f = f.split_whitespace().collect::<Vec<_>>().join(" ");
        f.len() > t.len() && f.starts_with(&t) && !t.ends_with('\u{2026}')
    });
    let n = t.chars().count();
    if !cut_from_first && n <= max {
        return t;
    }
    let keep: String = t.chars().take(max.min(n)).collect();
    // the next character after the kept part: a cut between words keeps the last word
    let whole_last = if cut_from_first && n <= max {
        first.is_some_and(|f| {
            let f = f.split_whitespace().collect::<Vec<_>>().join(" ");
            f[t.len()..].starts_with(' ')
        })
    } else {
        t.chars()
            .nth(keep.chars().count())
            .is_some_and(char::is_whitespace)
    };
    let body = if whole_last {
        keep.trim_end().to_string()
    } else {
        match keep.rfind(' ') {
            Some(i) if i > 0 => keep[..i].to_string(),
            _ => keep,
        }
    };
    let body = body.trim_end_matches([',', ';', ':', '-', ' ']);
    format!("{body}\u{2026}")
}

/// Longest title the list and the FROM line show, in characters.
pub const TITLE_MAX: usize = 80;

/// The [`SUGGESTIONS`] conversations with the newest message of the person, without sub-agent
/// transcripts and without "Not mine". Only conversations: a thread with at least one answer of an
/// AI — a memory file, project instructions, rules or a note the person imported is a document of
/// hers, not a chat to carry on (its records are all `user`). Nothing is chosen from it by itself.
pub fn suggestions(conn: &Connection, limit: usize, now: i64) -> Result<Vec<Suggestion>> {
    let mut st = conn.prepare_cached(
        "SELECT c.id, coalesce(nullif(trim(c.title), ''), \
                  (SELECT substr(r2.text, 1, 80) FROM records r2 WHERE r2.conversation_id = c.id AND r2.author = 'human' \
                    AND r2.is_current = 1 ORDER BY r2.position, r2.num LIMIT 1), 'Untitled'), \
                coalesce(k.label, s.kind), s.kind, x.last_at, (c.resting = 1 OR c.ended_at <= ?2), c.space_id, \
                (SELECT r3.text FROM records r3 WHERE r3.conversation_id = c.id AND r3.author = 'human' \
                    AND r3.is_current = 1 ORDER BY r3.position, r3.num LIMIT 1) \
           FROM (SELECT r.conversation_id AS cid, max(r.created_at) AS last_at FROM records r \
                  WHERE r.author = 'human' AND r.speaker = 'user' AND r.is_current = 1 AND r.hidden = 0 \
                    AND r.conversation_id IS NOT NULL \
                  GROUP BY r.conversation_id) x \
           JOIN conversations c ON c.id = x.cid JOIN sources s ON s.id = c.source_id \
           LEFT JOIN source_kinds k ON k.kind = s.kind \
          WHERE c.not_mine = 0 AND json_extract(c.meta, '$.parent_session') IS NULL \
            AND EXISTS (SELECT 1 FROM records a WHERE a.conversation_id = c.id \
                         AND a.speaker = 'assistant' AND a.is_current = 1) \
          ORDER BY x.last_at DESC, c.id LIMIT ?1",
    )?;
    let rows = st.query_map(
        params![i64::try_from(limit).unwrap_or(5), now - REST_MS],
        |r| {
            let kind: String = r.get(3)?;
            Ok(Suggestion {
                id: r.get(0)?,
                title: shown_title(
                    &r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(7)?.as_deref(),
                    TITLE_MAX,
                ),
                source: r.get(2)?,
                mcp: MCP_SOURCES.contains(&kind.as_str()),
                source_kind: kind,
                last_human_at: r.get(4)?,
                resting: r.get::<_, i64>(5)? == 1,
                space_id: r.get(6)?,
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The steps "Refresh first" queues for one conversation (§4): J1, J5, J6, J7, J8.
pub const REFRESH_STEPS: [&str; 5] = [
    "classify",
    "detect_lessons",
    "merge_lessons",
    "extract_prefs_decisions",
    "extract_directions",
];

/// Priorities of the refresh: above the whole pipeline (spec 05 priority 1; the code counts up,
/// the steps of the pipeline use 15–30), stepped so classification runs first and the merge last.
const REFRESH_PRIORITY: [i64; 5] = [35, 34, 33, 34, 34];

/// What "Refresh first" would do, for the confirmation (02 §2.2).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RefreshPlan {
    /// The conversation.
    pub conversation: String,
    /// Steps in order.
    pub steps: Vec<&'static str>,
    /// AI mode of the steps for this conversation's space: `api`, `local` or `no_ai`.
    pub mode: String,
    /// Records of the conversation that the steps would read.
    pub records: u64,
    /// Their tokens, roughly (characters / 4).
    pub tokens: u64,
    /// Estimated cost in USD (0 without a paid model).
    pub cost_usd: f64,
    /// The source can write its own wrap-up (`wrap_up_session`), which costs nothing (§4).
    pub suggest_wrap_up: bool,
    /// The line the confirmation shows.
    pub line: String,
}

/// The mode a step runs in for a space: the setting, capped by the space's `ai_access` (05 §2.1).
fn mode_for(conn: &Connection, space: Option<&str>) -> Result<String> {
    let set = crate::db::get_setting(conn, "memory.mode")?
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "no_ai".into());
    let access: Option<String> = match space {
        Some(s) => conn
            .query_row("SELECT ai_access FROM spaces WHERE id = ?1", [s], |r| {
                r.get(0)
            })
            .optional()?,
        None => None,
    };
    Ok(match (set.as_str(), access.as_deref()) {
        (_, Some("none")) => "no_ai".into(),
        ("api", Some("local_only")) => "local".into(),
        (m, _) => m.to_string(),
    })
}

/// The plan of "Refresh first" for a conversation.
pub fn refresh_plan(conn: &Connection, conv_id: &str, now: i64) -> Result<RefreshPlan> {
    let conv = conversation(conn, conv_id, now)?
        .ok_or_else(|| Error::NotFound(format!("conversation {conv_id}")))?;
    let (records, chars): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(char_count), 0) FROM records \
          WHERE conversation_id = ?1 AND is_current = 1 AND hidden = 0 AND ai_excluded = 0",
        [conv_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mode = mode_for(conn, conv.space_id.as_deref())?;
    let tokens = u64::try_from(chars.div_euclid(4)).unwrap_or(0);
    // a paid model reads the conversation once per step that sends it (four of the five)
    let cost_usd = if mode == "api" {
        (tokens as f64 * 4.0 + 8_000.0) * 3.0 / 1_000_000.0
    } else {
        0.0
    };
    let mcp = MCP_SOURCES.contains(&conv.source_kind.as_str());
    let line = match mode.as_str() {
        "api" => format!(
            "Uses ~{}k tokens \u{b7} ~{cost_usd:.2} USD \u{b7} your AI account \u{b7} {records} entries",
            (tokens * 4 + 8_000).div_ceil(1000)
        ),
        "local" => format!("Runs on this Mac \u{b7} free \u{b7} {records} entries"),
        _ => format!("No AI: rules only \u{b7} free \u{b7} {records} entries"),
    };
    Ok(RefreshPlan {
        conversation: conv.id,
        steps: REFRESH_STEPS.to_vec(),
        mode,
        records: u64::try_from(records).unwrap_or(0),
        tokens,
        cost_usd,
        suggest_wrap_up: mcp,
        line,
    })
}

/// Queue "Refresh first" for a conversation, after the person's yes: exactly the steps of
/// [`REFRESH_STEPS`], limited to this conversation, even if it is not resting yet. Every step marks
/// the conversation as looked at up to its newest record, so the normal processing that comes later
/// has nothing to do for it (and a grown conversation goes through the steps' own pairing, 05 §1.4).
/// Returns the job ids in step order.
pub fn refresh(conn: &Connection, conv_id: &str, now: i64) -> Result<Vec<String>> {
    if conversation(conn, conv_id, now)?.is_none() {
        return Err(Error::NotFound(format!("conversation {conv_id}")));
    }
    let mut ids = Vec::new();
    for (k, step) in REFRESH_STEPS.iter().enumerate() {
        let payload: Value = match *step {
            "classify" => json!({ "conversation_id": conv_id, "carry_over": true }),
            "merge_lessons" => json!({ "carry_over": conv_id }),
            _ => json!({ "conversations": [conv_id], "carry_over": true }),
        };
        ids.push(jobs::enqueue(
            conn,
            step,
            &payload,
            REFRESH_PRIORITY[k],
            Some(&format!("carry:{conv_id}:{step}")),
            now,
        )?);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_title_ends_at_a_word_with_an_ellipsis() {
        let first = "How should I structure the kickoff call so the deliverable stays simple?";
        assert_eq!(
            shown_title(
                "How should I structure the kickoff call so the deliverable stays simpl",
                Some(first),
                80
            ),
            "How should I structure the kickoff call so the deliverable stays\u{2026}"
        );
        // cut between two words: the last word stays
        assert_eq!(
            shown_title("How should I structure the kickoff call", Some(first), 80),
            "How should I structure the kickoff call\u{2026}"
        );
        // a real title stays as it is
        assert_eq!(shown_title("Kickoff call", Some(first), 80), "Kickoff call");
        assert_eq!(shown_title("Kickoff call", None, 80), "Kickoff call");
        // too long without a first message: cut at a word
        let long = "word ".repeat(30);
        let t = shown_title(&long, None, 80);
        assert!(t.ends_with("word\u{2026}"), "{t}");
        assert!(t.chars().count() <= 81);
    }

    #[test]
    fn the_marker_and_the_steps_are_the_spec_s() {
        assert_eq!(
            NOT_PROCESSED,
            "not yet processed \u{2013} the last part is quoted, not summarised"
        );
        assert_eq!(REFRESH_STEPS.len(), 5);
        assert!(REFRESH_PRIORITY[0] > REFRESH_PRIORITY[2]);
        assert!(REFRESH_PRIORITY.iter().all(|p| *p > 30 && *p < 40));
    }
}
