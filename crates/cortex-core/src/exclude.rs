//! Exclusion rules (04 §10): the rule syntax ([`parse`], [`Rule::matches`]), the rules stored in
//! `exclusion_rules`, pipeline step S4 ([`S4`]) and what a rule does to records that are already there
//! ([`preview`], [`apply_batch`], [`run_apply_job`], [`bring_back`]).
//!
//! What a rule does:
//! - `keep-out` — a message that arrives later is not stored, not sealed and not counted, except in
//!   `exclusion_rules.hits` and `sources.stats.excluded`. Records that are already sealed cannot be
//!   unsealed: applied to them, the rule hides them (the "Hide them" answer of §10.3).
//! - `hide` — stored and sealed, `records.hidden = 1` with reason `exclusion`: out of search, canvas,
//!   counters and everything a later stage reads.
//! - `seal-only` — stored, sealed, visible and searchable, `records.ai_excluded = 1`: never embedded,
//!   extracted or given to an AI.
//!
//! The sealed text and the ledger entries of records never change. The ledger gets one system entry
//! `exclusion_rule` per new, changed, switched or removed rule, carrying only the SHA-256 of the rule
//! text (D-017: `add` + payload `system`, as 06 has no `note` op).

mod syntax;

pub use syntax::{
    is_comment, line_for, parse, parse_in, parse_lines, Action, Candidate, Condition, ConvFacts,
    Field, Op, Rule, RuleError,
};

use crate::clock::Clock;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ingest::{NormConversation, NormMessage};
use crate::jobs;
use crate::ledger::{AppendRequest, Ledger};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// SQL condition for "a later stage may read this record" (03 "visible"): alias-free column names.
pub const VISIBLE_SQL: &str = "is_current = 1 AND hidden = 0";
/// SQL condition for "this record may be embedded, extracted or sent to an AI" (04 §10.1).
pub const AI_READABLE_SQL: &str = "is_current = 1 AND hidden = 0 AND ai_excluded = 0";
/// Records looked at per transaction when a rule is applied to the existing record.
pub const APPLY_BATCH: usize = 500;
/// `text` conditions are counted on a sample of this size in the preview (04 §10.3).
pub const PREVIEW_SAMPLE: u64 = 50_000;
const DAY_1990_MS: i64 = 631_152_000_000;

// ------------------------------------------------------------------------------------------------
// facts of a conversation
// ------------------------------------------------------------------------------------------------

struct FactInput<'a> {
    source_kind: &'a str,
    source_root: Option<&'a str>,
    external_id: Option<&'a str>,
    title: Option<&'a str>,
    meta: &'a Value,
    project_path: Option<&'a str>,
    project_name: Option<&'a str>,
}

fn meta_str<'a>(meta: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| meta.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
}

fn meta_list(meta: &Value, key: &str) -> Vec<String> {
    match meta.get(key) {
        Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn tags_of(meta: &Value) -> Vec<String> {
    meta_list(meta, "tags")
        .iter()
        .map(|t| t.trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn push_unique(v: &mut Vec<String>, s: &str) {
    let s = if s.len() > 1 {
        s.trim_end_matches('/')
    } else {
        s
    };
    if !s.is_empty() && !v.iter().any(|x| x == s) {
        v.push(s.to_string());
    }
}

/// Where the rule fields come from (the intermediate-model fields parked in `meta`): `cwd`, `file`,
/// `path` (absolute, or relative to the source folder), `folder`, `tags`, `chat` / `channel`,
/// `app` / `client`, `lang`, `project`.
fn build_facts(i: &FactInput<'_>) -> ConvFacts {
    let mut f = ConvFacts {
        source: i.source_kind.to_string(),
        conversation: i.external_id.map(str::to_string),
        title: i.title.filter(|t| !t.is_empty()).map(str::to_string),
        tags: tags_of(i.meta),
        app: meta_str(i.meta, &["app", "client"]).map(str::to_string),
        lang: meta_str(i.meta, &["lang"]).map(str::to_string),
        ..ConvFacts::default()
    };
    f.chat = meta_str(i.meta, &["chat", "channel"])
        .map(str::to_string)
        .or_else(|| f.title.clone());
    for p in [
        i.project_path,
        meta_str(i.meta, &["cwd"]),
        meta_str(i.meta, &["file"]),
    ]
    .into_iter()
    .flatten()
    {
        push_unique(&mut f.paths, p);
    }
    for folder in meta_list(i.meta, "folder") {
        push_unique(&mut f.folders, folder.trim_matches('/'));
    }
    if let Some(p) = meta_str(i.meta, &["path"]) {
        if p.starts_with('/') {
            push_unique(&mut f.paths, p);
        } else {
            let rel = p.trim_start_matches("./");
            if let Some(root) = i.source_root.filter(|r| r.starts_with('/')) {
                push_unique(
                    &mut f.paths,
                    &format!("{}/{rel}", root.trim_end_matches('/')),
                );
            }
            if f.folders.is_empty() {
                if let Some((dir, _)) = rel.rsplit_once('/') {
                    push_unique(&mut f.folders, dir);
                }
            }
        }
    }
    if let Some(n) = i.project_name {
        push_unique(&mut f.projects, n);
    }
    if let Some(n) = meta_str(i.meta, &["project"]) {
        push_unique(&mut f.projects, n);
    }
    if let Some(p) = i.project_path {
        if i.project_name.is_none() {
            push_unique(&mut f.projects, &crate::ingest::project_name(p));
        }
    }
    f
}

// ------------------------------------------------------------------------------------------------
// stored rules
// ------------------------------------------------------------------------------------------------

/// A row of `exclusion_rules`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StoredRule {
    /// `exc_…`
    pub id: String,
    /// `source`, `folder`, `project`, `keyword`, `chat` or `rule` (03).
    pub kind: String,
    /// The rule line as written.
    pub rule: String,
    /// The parsed rule (JSON AST).
    pub parsed: Value,
    /// `keep-out`, `hide` or `seal-only`.
    pub action: String,
    /// Is it applied to what arrives?
    pub enabled: bool,
    /// Was it applied to the records that existed when it was added?
    pub retroactive: bool,
    /// Messages kept out plus records hidden or sealed-only by it.
    pub hits: u64,
    /// Stored records it currently hides or keeps from AIs ("Bring these N entries back").
    pub affected: u64,
    /// The ledger entry of its latest change.
    pub ledger_seq: Option<i64>,
    /// `user`, `ai` or `system`.
    pub created_by: String,
    /// ms
    pub created_at: i64,
}

const RULE_COLS: &str = "id, kind, pattern, parsed, action, enabled, retroactive, hits, ledger_seq, created_by, created_at, \
    (SELECT count(*) FROM exclusion_matches m WHERE m.rule_id = exclusion_rules.id)";

fn rule_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredRule> {
    let action: String = r.get(4)?;
    Ok(StoredRule {
        id: r.get(0)?,
        kind: r.get(1)?,
        rule: r.get(2)?,
        parsed: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
        action: Action::from_name(&action).map_or(action, |a| a.as_str().to_string()),
        enabled: r.get::<_, i64>(5)? == 1,
        retroactive: r.get::<_, i64>(6)? == 1,
        hits: u64::try_from(r.get::<_, i64>(7)?).unwrap_or(0),
        ledger_seq: r.get(8)?,
        created_by: r.get(9)?,
        created_at: r.get(10)?,
        affected: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(0),
    })
}

/// All rules, oldest first.
pub fn list_rules(conn: &Connection) -> Result<Vec<StoredRule>> {
    let mut st = conn.prepare(&format!(
        "SELECT {RULE_COLS} FROM exclusion_rules ORDER BY created_at, id"
    ))?;
    let rows = st.query_map([], rule_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One rule.
pub fn get_rule(conn: &Connection, id: &str) -> Result<StoredRule> {
    conn.query_row(
        &format!("SELECT {RULE_COLS} FROM exclusion_rules WHERE id = ?1"),
        [id],
        rule_row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.into()))
}

/// SHA-256 of the rule text, hex: all the ledger says about a rule (it may name a client).
#[must_use]
pub fn rule_sha(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn clean_line(text: &str) -> String {
    cortex_verify::hash::normalize(text).trim().to_string()
}

fn rule_entry(
    conn: &Connection,
    ledger: &Ledger<'_>,
    change: &str,
    action: Action,
    text: &str,
    previous: Option<&str>,
) -> Result<i64> {
    let mut pairs = vec![
        ("action", action.as_str().to_string()),
        ("change", change.to_string()),
        ("event", "exclusion_rule".to_string()),
        ("rule_sha", rule_sha(text)),
    ];
    if let Some(p) = previous {
        pairs.push(("previous_sha", rule_sha(p)));
    }
    let a = ledger.append(conn, &AppendRequest::system("exclusion_rule", &pairs))?;
    Ok(i64::try_from(a.seq).unwrap_or(i64::MAX))
}

fn parse_for_store(text: &str) -> Result<(String, Rule)> {
    let line = clean_line(text);
    let rule = parse(&line).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok((line, rule))
}

/// Save a new rule (04 §10.3): parsed first — a line with a syntax error or an invalid regex is not
/// stored —, then one ledger entry and the row. `retroactive` records the answer to "apply to what
/// is already there?"; the work itself is [`apply_batch`] / [`run_apply_job`]. Must run inside
/// `BEGIN IMMEDIATE`.
pub fn add_rule(
    conn: &Connection,
    ledger: &Ledger<'_>,
    text: &str,
    created_by: &str,
    retroactive: bool,
) -> Result<StoredRule> {
    if !["user", "ai", "system"].contains(&created_by) {
        return Err(Error::Invalid(format!("unknown creator {created_by}")));
    }
    let (line, rule) = parse_for_store(text)?;
    let twin: Option<String> = conn
        .query_row(
            "SELECT id FROM exclusion_rules WHERE pattern = ?1",
            [&line],
            |r| r.get(0),
        )
        .optional()?;
    if twin.is_some() {
        return Err(Error::Invalid("This rule already exists.".into()));
    }
    let seq = rule_entry(conn, ledger, "added", rule.action, &line, None)?;
    let id = new_id("exc");
    conn.execute(
        "INSERT INTO exclusion_rules(id, kind, pattern, parsed, action, scope, retroactive, ledger_seq, created_by, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            id,
            rule.kind(),
            line,
            rule.ast().to_string(),
            rule.action.db(),
            if retroactive { "all" } else { "future" },
            i64::from(retroactive),
            seq,
            created_by,
            ledger.clock.now_ms()
        ],
    )?;
    get_rule(conn, &id)
}

/// Replace the text of a rule (ledger: `change=changed` with the old and the new hash). Records the
/// old text hid stay as they are until they are brought back. Must run inside `BEGIN IMMEDIATE`.
pub fn update_rule(
    conn: &Connection,
    ledger: &Ledger<'_>,
    id: &str,
    text: &str,
) -> Result<StoredRule> {
    let old = get_rule(conn, id)?;
    let (line, rule) = parse_for_store(text)?;
    if line == old.rule {
        return Ok(old);
    }
    let seq = rule_entry(conn, ledger, "changed", rule.action, &line, Some(&old.rule))?;
    conn.execute(
        "UPDATE exclusion_rules SET kind = ?2, pattern = ?3, parsed = ?4, action = ?5, ledger_seq = ?6 WHERE id = ?1",
        params![id, rule.kind(), line, rule.ast().to_string(), rule.action.db(), seq],
    )?;
    get_rule(conn, id)
}

/// Switch a rule on or off (ledger: `change=enabled|disabled`). Off stops it for everything that
/// arrives; what it hid stays hidden until [`bring_back`]. Gaps of `keep-out` stay gaps: those
/// messages were never stored, importing the source again brings them in, sealed then.
/// Must run inside `BEGIN IMMEDIATE`.
pub fn set_enabled(
    conn: &Connection,
    ledger: &Ledger<'_>,
    id: &str,
    enabled: bool,
) -> Result<StoredRule> {
    let old = get_rule(conn, id)?;
    if old.enabled == enabled {
        return Ok(old);
    }
    let action = Action::from_name(&old.action).unwrap_or(Action::KeepOut);
    let change = if enabled { "enabled" } else { "disabled" };
    let seq = rule_entry(conn, ledger, change, action, &old.rule, None)?;
    conn.execute(
        "UPDATE exclusion_rules SET enabled = ?2, ledger_seq = ?3 WHERE id = ?1",
        params![id, i64::from(enabled), seq],
    )?;
    get_rule(conn, id)
}

/// What [`bring_back`] and [`delete_rule`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct BroughtBack {
    /// Records visible again.
    pub restored: u64,
    /// Records an AI may read again.
    pub ai_restored: u64,
    /// Records that stay hidden for another reason (another rule, "Not mine").
    pub still_hidden: u64,
    /// Records of this rule not looked at yet (call again).
    pub remaining: u64,
}

/// "Bring these N entries back" (04 §10.3) for a rule that is switched off: up to `limit` records it
/// hid or kept from AIs get their flags back, unless another rule or "Not mine" still holds them. The
/// full-text index follows by trigger; chunks come back with the next `chunk` job.
pub fn bring_back(conn: &Connection, rule_id: &str, limit: usize) -> Result<BroughtBack> {
    let rule = get_rule(conn, rule_id)?;
    if rule.enabled {
        return Err(Error::Invalid(
            "Switch the rule off before bringing its entries back.".into(),
        ));
    }
    let links: Vec<(String, String)> = {
        let mut st = conn.prepare(
            "SELECT record_id, effect FROM exclusion_matches WHERE rule_id = ?1 ORDER BY record_id LIMIT ?2",
        )?;
        let rows = st.query_map(
            params![rule_id, i64::try_from(limit).unwrap_or(i64::MAX)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut out = BroughtBack::default();
    for (rec, effect) in &links {
        conn.execute(
            "DELETE FROM exclusion_matches WHERE rule_id = ?1 AND record_id = ?2",
            params![rule_id, rec],
        )?;
        if effect == "hide" {
            let n = conn.execute(
                "UPDATE records SET hidden = 0, hidden_reason = NULL WHERE id = ?1 AND hidden_reason = 'exclusion'
                   AND NOT EXISTS (SELECT 1 FROM exclusion_matches WHERE record_id = ?1 AND effect = 'hide')",
                [rec],
            )?;
            if n == 1 {
                out.restored += 1;
            } else {
                out.still_hidden += 1;
            }
        } else {
            let n = conn.execute(
                "UPDATE records SET ai_excluded = 0 WHERE id = ?1 AND ai_excluded = 1
                   AND NOT EXISTS (SELECT 1 FROM exclusion_matches WHERE record_id = ?1 AND effect = 'seal_only')",
                [rec],
            )?;
            out.ai_restored += u64::try_from(n).unwrap_or(0);
        }
    }
    let left: i64 = conn.query_row(
        "SELECT count(*) FROM exclusion_matches WHERE rule_id = ?1",
        [rule_id],
        |r| r.get(0),
    )?;
    out.remaining = u64::try_from(left).unwrap_or(0);
    Ok(out)
}

/// Remove a rule (ledger: `change=removed`). With `restore` everything it hid comes back first;
/// without, those records stay hidden. Must run inside `BEGIN IMMEDIATE`.
pub fn delete_rule(
    conn: &Connection,
    ledger: &Ledger<'_>,
    id: &str,
    restore: bool,
) -> Result<BroughtBack> {
    let old = get_rule(conn, id)?;
    let mut out = BroughtBack::default();
    if restore {
        conn.execute("UPDATE exclusion_rules SET enabled = 0 WHERE id = ?1", [id])?;
        loop {
            let b = bring_back(conn, id, 5_000)?;
            out.restored += b.restored;
            out.ai_restored += b.ai_restored;
            out.still_hidden += b.still_hidden;
            if b.remaining == 0 {
                break;
            }
        }
    }
    let action = Action::from_name(&old.action).unwrap_or(Action::KeepOut);
    rule_entry(conn, ledger, "removed", action, &old.rule, None)?;
    conn.execute("DELETE FROM exclusion_rules WHERE id = ?1", [id])?;
    Ok(out)
}

// ------------------------------------------------------------------------------------------------
// the enabled rules in front of a candidate
// ------------------------------------------------------------------------------------------------

/// The rules a candidate ran into, by rule id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// `keep-out` rules: do not store.
    pub keep_out: Vec<String>,
    /// `hide` rules: store hidden.
    pub hide: Vec<String>,
    /// `seal-only` rules: store, never give to an AI.
    pub seal_only: Vec<String>,
}

impl Verdict {
    /// No rule matched.
    #[must_use]
    pub fn is_clear(&self) -> bool {
        self.keep_out.is_empty() && self.hide.is_empty() && self.seal_only.is_empty()
    }
}

/// The enabled rules, parsed.
#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    rules: Vec<(String, Rule)>,
}

impl RuleSet {
    /// Load the enabled rules. A stored line that no longer parses is skipped and logged (by id, never
    /// by text).
    pub fn load(conn: &Connection) -> Result<Self> {
        let mut st = conn.prepare(
            "SELECT id, pattern FROM exclusion_rules WHERE enabled = 1 ORDER BY created_at, id",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut rules = Vec::new();
        for row in rows {
            let (id, text) = row?;
            match parse(&text) {
                Ok(r) => rules.push((id, r)),
                Err(e) => {
                    tracing::warn!(event = "exclude.rule_unreadable", rule = %id, column = ?e.column());
                }
            }
        }
        Ok(Self { rules })
    }

    /// A set from rules in hand (tests, previews).
    #[must_use]
    pub fn of(rules: Vec<(String, Rule)>) -> Self {
        Self { rules }
    }

    /// No enabled rule.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Does any rule read the text?
    #[must_use]
    pub fn needs_text(&self) -> bool {
        self.rules.iter().any(|(_, r)| r.needs_text())
    }

    /// Every rule against one candidate. Pure.
    #[must_use]
    pub fn judge(&self, c: &Candidate<'_>) -> Verdict {
        let mut v = Verdict::default();
        for (id, r) in &self.rules {
            if r.matches(c) {
                match r.action {
                    Action::KeepOut => v.keep_out.push(id.clone()),
                    Action::Hide => v.hide.push(id.clone()),
                    Action::SealOnly => v.seal_only.push(id.clone()),
                }
            }
        }
        v
    }
}

// ------------------------------------------------------------------------------------------------
// S4: in front of the store
// ------------------------------------------------------------------------------------------------

/// Pipeline step S4 for one batch (04 §S4): every message is judged before anything of the batch is
/// stored. `keep-out` messages leave the batch; if nothing is left, not even the conversation row is
/// written. `hide` and `seal-only` are remembered per kept message and set when it is stored. Sources
/// and projects marked "Not mine" (04 §11) pass their mark on to what arrives.
#[derive(Debug, Default)]
pub struct S4 {
    drop: Vec<bool>,
    verdicts: Vec<Verdict>,
    excluded: u64,
    nothing_left: bool,
    scrubbed: Option<NormConversation>,
    not_mine: bool,
    record_marks: bool,
}

impl S4 {
    /// Judge a batch. Counts `exclusion_rules.hits` and `sources.stats.excluded` for what is kept out.
    /// Must run in the batch's transaction.
    pub fn run(
        tx: &Connection,
        source_id: &str,
        source_kind: &str,
        family: &str,
        conv: &NormConversation,
        messages: &[NormMessage],
        now: i64,
    ) -> Result<Self> {
        let (not_mine, record_marks) =
            crate::not_mine::arriving(tx, source_id, conv.project_path.as_deref())?;
        let mut s4 = S4 {
            not_mine,
            record_marks,
            ..S4::default()
        };
        let set = RuleSet::load(tx)?;
        if set.is_empty() || messages.is_empty() {
            return Ok(s4);
        }
        let facts = import_facts(tx, source_id, source_kind, family, conv)?;
        let needs_text = set.needs_text();
        let plausible = |c: i64| (c <= now + 300_000 && c >= DAY_1990_MS).then_some(c);
        let started = conv.meta.get("started_at").and_then(Value::as_i64);
        let mut prev: Option<i64> = None;
        let mut hits: HashMap<String, i64> = HashMap::new();
        let mut kept_any = false;
        for m in messages {
            let text: Cow<'_, str> = if needs_text {
                match crate::ingest::normalize_text(&m.text, &m.speaker) {
                    Some((t, _)) => Cow::Owned(t),
                    None => Cow::Borrowed(""),
                }
            } else {
                Cow::Borrowed(m.text.trim())
            };
            if text.is_empty() {
                // dropped as empty by S3, not a case for the rules
                s4.drop.push(false);
                s4.verdicts.push(Verdict::default());
                continue;
            }
            // the time S3 will give the message (04 §S3 step 5–6)
            let at = match m.claimed_at_ms {
                Some(c) => plausible(c),
                None => prev.map(|p| p + 1).or(started).and_then(plausible),
            };
            if at.is_some() {
                prev = at;
            }
            let own_tags = tags_of(&m.meta);
            let v = set.judge(&Candidate {
                conv: &facts,
                speaker: &m.speaker,
                sender: m.display_name.as_deref(),
                text: &text,
                at_ms: at.or(Some(now)),
                tags: &own_tags,
                app: meta_str(&m.meta, &["app", "client"]),
                lang: meta_str(&m.meta, &["lang"]),
            });
            if v.keep_out.is_empty() {
                kept_any = true;
                s4.drop.push(false);
                s4.verdicts.push(v);
            } else {
                for id in v.keep_out {
                    *hits.entry(id).or_insert(0) += 1;
                }
                s4.drop.push(true);
                s4.excluded += 1;
            }
        }
        if s4.excluded == 0 {
            return Ok(s4);
        }
        for (id, n) in &hits {
            tx.execute(
                "UPDATE exclusion_rules SET hits = hits + ?2 WHERE id = ?1",
                params![id, n],
            )?;
        }
        tx.execute(
            "UPDATE sources SET stats = json_set(stats, '$.excluded', coalesce(json_extract(stats, '$.excluded'), 0) + ?2) WHERE id = ?1",
            params![source_id, i64::try_from(s4.excluded).unwrap_or(i64::MAX)],
        )?;
        s4.nothing_left = !kept_any;
        // a title derived from a message that stays out must stay out too
        if let Some(t) = conv.derived_title.as_deref() {
            let probe = t.trim().trim_end_matches('\u{2026}').trim_end();
            let leaks = !probe.is_empty()
                && messages
                    .iter()
                    .zip(&s4.drop)
                    .any(|(m, d)| *d && m.text.contains(probe));
            if leaks {
                let mut c = conv.clone();
                c.derived_title = messages
                    .iter()
                    .zip(&s4.drop)
                    .find(|(m, d)| !**d && m.speaker == "user" && !m.text.trim().is_empty())
                    .map(|(m, _)| m.text.trim().chars().take(80).collect());
                s4.scrubbed = Some(c);
            }
        }
        Ok(s4)
    }

    /// Messages kept out of the record in this batch.
    #[must_use]
    pub fn excluded(&self) -> u64 {
        self.excluded
    }

    /// Every message of the batch is kept out: nothing of it may be stored, not even the conversation.
    #[must_use]
    pub fn nothing_left(&self) -> bool {
        self.nothing_left
    }

    /// The conversation to store: the given one, or a copy without a title derived from a message that
    /// was kept out.
    #[must_use]
    pub fn conversation<'a>(&'a self, given: &'a NormConversation) -> &'a NormConversation {
        self.scrubbed.as_ref().unwrap_or(given)
    }

    /// The messages that go on to S5–S9, in order.
    #[must_use]
    pub fn kept<'m>(&self, messages: &'m [NormMessage]) -> Vec<&'m NormMessage> {
        if self.drop.len() != messages.len() {
            return messages.iter().collect();
        }
        messages
            .iter()
            .zip(&self.drop)
            .filter(|(_, d)| !**d)
            .map(|(m, _)| m)
            .collect()
    }

    /// `records.hidden_reason` for the `k`-th kept message: `not_mine` when its conversation, source
    /// or project is marked, `exclusion` when a `hide` rule matched.
    #[must_use]
    pub fn hidden_reason(&self, k: usize, conversation_not_mine: bool) -> Option<String> {
        if conversation_not_mine || self.not_mine {
            return Some("not_mine".into());
        }
        self.verdicts
            .get(k)
            .filter(|v| !v.hide.is_empty())
            .map(|_| "exclusion".into())
    }

    /// After the `k`-th kept message was stored as `record_id`: remember which rules hid it or keep
    /// it from AIs, set `ai_excluded`, count the hits, and pass a "Not mine" mark of the source or
    /// project on to the conversation.
    pub fn stored(&self, tx: &Connection, k: usize, record_id: &str, now: i64) -> Result<()> {
        if self.not_mine {
            tx.execute(
                "UPDATE conversations SET not_mine = 1, not_mine_at = ?2
                  WHERE not_mine = 0 AND id = (SELECT conversation_id FROM records WHERE id = ?1)",
                params![record_id, now],
            )?;
        }
        if self.record_marks {
            // a newer version of a message marked "This message isn't mine" inherits the mark
            tx.execute(
                "UPDATE records SET hidden = 1, hidden_reason = 'not_mine'
                  WHERE id = ?1 AND coalesce(hidden_reason, '') <> 'not_mine'
                    AND (SELECT o.hidden_reason FROM records o WHERE o.id = records.version_of) = 'not_mine'",
                [record_id],
            )?;
        }
        let Some(v) = self.verdicts.get(k).filter(|v| !v.is_clear()) else {
            return Ok(());
        };
        for (ids, effect) in [(&v.hide, "hide"), (&v.seal_only, "seal_only")] {
            for id in ids {
                link(tx, id, record_id, effect, now)?;
            }
        }
        if !v.seal_only.is_empty() {
            tx.execute(
                "UPDATE records SET ai_excluded = 1 WHERE id = ?1",
                [record_id],
            )?;
        }
        Ok(())
    }
}

/// Remember that `rule` holds `record`; counts a hit when the link is new.
fn link(conn: &Connection, rule: &str, record: &str, effect: &str, now: i64) -> Result<bool> {
    let n = conn.execute(
        "INSERT OR IGNORE INTO exclusion_matches(rule_id, record_id, effect, at) VALUES (?1,?2,?3,?4)",
        params![rule, record, effect, now],
    )?;
    if n == 1 {
        conn.execute(
            "UPDATE exclusion_rules SET hits = hits + 1 WHERE id = ?1",
            [rule],
        )?;
    }
    Ok(n == 1)
}

fn import_facts(
    tx: &Connection,
    source_id: &str,
    source_kind: &str,
    family: &str,
    conv: &NormConversation,
) -> Result<ConvFacts> {
    let root: Option<String> = tx
        .query_row(
            "SELECT path_or_url FROM sources WHERE id = ?1",
            [source_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    // the conversation may exist from an earlier batch: its stored title and project count too
    let stored: Option<(Option<String>, Option<String>)> = tx
        .query_row(
            "SELECT c.title, p.name FROM conversations c LEFT JOIN projects p ON p.id = c.project_id WHERE c.conv_key = ?1",
            [format!("{family}:{}", conv.external_id)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (stored_title, mut project) = stored.unwrap_or((None, None));
    if project.is_none() {
        if let Some(p) = &conv.project_path {
            project = tx
                .query_row("SELECT name FROM projects WHERE path = ?1", [p], |r| {
                    r.get(0)
                })
                .optional()?;
        }
    }
    let title = conv
        .title
        .as_deref()
        .or(stored_title.as_deref())
        .or(conv.derived_title.as_deref());
    Ok(build_facts(&FactInput {
        source_kind,
        source_root: root.as_deref(),
        external_id: Some(&conv.external_id),
        title,
        meta: &conv.meta,
        project_path: conv.project_path.as_deref(),
        project_name: project.as_deref(),
    }))
}

// ------------------------------------------------------------------------------------------------
// a rule and the records that are already there
// ------------------------------------------------------------------------------------------------

struct Stored {
    num: i64,
    id: String,
    conv: Option<String>,
    source: String,
    project: Option<String>,
    speaker: String,
    sender: Option<String>,
    text: String,
    at: i64,
    lang: Option<String>,
    meta: Value,
}

type FactsRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[derive(Default)]
struct FactsCache(HashMap<String, Rc<ConvFacts>>);

impl FactsCache {
    fn get(&mut self, conn: &Connection, r: &Stored) -> Result<Rc<ConvFacts>> {
        let key = format!(
            "{}|{}|{}",
            r.source,
            r.conv.as_deref().unwrap_or(""),
            r.project.as_deref().unwrap_or("")
        );
        if let Some(f) = self.0.get(&key) {
            return Ok(f.clone());
        }
        let row: Option<FactsRow> = conn
            .query_row(
                "SELECT s.kind, s.path_or_url, c.external_id, c.title, c.meta, p.path, p.name
                   FROM sources s LEFT JOIN conversations c ON c.id = ?2
                   LEFT JOIN projects p ON p.id = coalesce(?3, c.project_id) WHERE s.id = ?1",
                params![r.source, r.conv, r.project],
                |x| {
                    Ok((
                        x.get(0)?,
                        x.get(1)?,
                        x.get(2)?,
                        x.get(3)?,
                        x.get(4)?,
                        x.get(5)?,
                        x.get(6)?,
                    ))
                },
            )
            .optional()?;
        let facts = match row {
            Some((kind, root, ext, title, meta, ppath, pname)) => {
                let meta: Value = meta
                    .and_then(|m| serde_json::from_str(&m).ok())
                    .unwrap_or(Value::Null);
                build_facts(&FactInput {
                    source_kind: &kind,
                    source_root: root.as_deref(),
                    external_id: ext.as_deref(),
                    title: title.as_deref(),
                    meta: &meta,
                    project_path: ppath.as_deref(),
                    project_name: pname.as_deref(),
                })
            }
            None => ConvFacts::default(),
        };
        let f = Rc::new(facts);
        self.0.insert(key, f.clone());
        Ok(f)
    }
}

/// Conditions that the database can answer with an index: the sources and speakers the rule can
/// match at all, and its time bounds. Everything else is matched row by row.
fn prefilter(conn: &Connection, rule: &Rule) -> Result<(String, Vec<rusqlite::types::Value>)> {
    let mut sql = String::new();
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    let probe = ConvFacts::default();
    if rule.conditions.iter().any(|k| k.field == Field::Source) {
        let sources: Vec<(String, String)> = {
            let mut st = conn.prepare("SELECT id, kind FROM sources")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let only_source = |kind: &str| {
            let facts = ConvFacts {
                source: kind.to_string(),
                ..ConvFacts::default()
            };
            let c = Candidate {
                conv: &facts,
                speaker: "",
                sender: None,
                text: "",
                at_ms: None,
                tags: &[],
                app: None,
                lang: None,
            };
            rule.conditions
                .iter()
                .filter(|k| k.field == Field::Source)
                .all(|k| k.holds(&c))
        };
        let ids: Vec<String> = sources
            .into_iter()
            .filter(|(_, kind)| only_source(kind))
            .map(|(id, _)| id)
            .collect();
        if ids.is_empty() {
            sql.push_str(" AND 0");
        } else {
            sql.push_str(" AND r.source_id IN (");
            sql.push_str(&vec!["?"; ids.len()].join(","));
            sql.push(')');
            args.extend(ids.into_iter().map(Into::into));
        }
    }
    if rule.conditions.iter().any(|k| k.field == Field::Speaker) {
        let speakers: Vec<&str> = ["user", "assistant", "machine", "other"]
            .into_iter()
            .filter(|s| {
                let c = Candidate {
                    conv: &probe,
                    speaker: s,
                    sender: None,
                    text: "",
                    at_ms: None,
                    tags: &[],
                    app: None,
                    lang: None,
                };
                rule.conditions
                    .iter()
                    .filter(|k| k.field == Field::Speaker)
                    .all(|k| k.holds(&c))
            })
            .collect();
        if speakers.is_empty() {
            sql.push_str(" AND 0");
        } else {
            sql.push_str(" AND r.speaker IN (");
            sql.push_str(&vec!["?"; speakers.len()].join(","));
            sql.push(')');
            args.extend(speakers.into_iter().map(|s| s.to_string().into()));
        }
    }
    for k in &rule.conditions {
        if let Some((before, t)) = k.bound() {
            sql.push_str(if before == k.negated {
                " AND r.created_at >= ?"
            } else {
                " AND r.created_at < ?"
            });
            args.push(t.into());
        }
    }
    Ok((sql, args))
}

/// One page of stored records after `after_num` that pass the prefilter, each with the answer of the
/// rule. Returns (rows fetched, last num).
fn scan_page(
    conn: &Connection,
    rule: &Rule,
    cache: &mut FactsCache,
    after_num: i64,
    limit: usize,
    every: i64,
    mut each: impl FnMut(&Stored, bool) -> Result<()>,
) -> Result<(usize, i64)> {
    let (pre, mut args) = prefilter(conn, rule)?;
    let text = if rule.needs_text() { "r.text" } else { "''" };
    let sample = if every > 1 {
        format!(" AND r.num % {every} = 0")
    } else {
        String::new()
    };
    let sql = format!(
        "SELECT r.num, r.id, r.conversation_id, r.source_id, r.project_id, r.speaker, r.speaker_name, {text},
                r.created_at, r.lang, r.meta
           FROM records r WHERE r.num > ?{pre}{sample} ORDER BY r.num LIMIT ?"
    );
    let mut all: Vec<rusqlite::types::Value> = vec![after_num.into()];
    all.append(&mut args);
    all.push(i64::try_from(limit).unwrap_or(i64::MAX).into());
    let rows: Vec<Stored> = {
        let mut st = conn.prepare(&sql)?;
        let it = st.query_map(params_from_iter(all.iter()), |r| {
            Ok(Stored {
                num: r.get(0)?,
                id: r.get(1)?,
                conv: r.get(2)?,
                source: r.get(3)?,
                project: r.get(4)?,
                speaker: r.get(5)?,
                sender: r.get(6)?,
                text: r.get(7)?,
                at: r.get(8)?,
                lang: r.get(9)?,
                meta: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or(Value::Null),
            })
        })?;
        it.collect::<std::result::Result<_, _>>()?
    };
    let mut last = after_num;
    for r in &rows {
        last = r.num;
        let facts = cache.get(conn, r)?;
        let own_tags = tags_of(&r.meta);
        let hit = rule.matches(&Candidate {
            conv: &facts,
            speaker: &r.speaker,
            sender: r.sender.as_deref(),
            text: &r.text,
            at_ms: Some(r.at),
            tags: &own_tags,
            app: meta_str(&r.meta, &["app", "client"]),
            lang: r.lang.as_deref().or(meta_str(&r.meta, &["lang"])),
        });
        each(r, hit)?;
    }
    Ok((rows.len(), last))
}

/// What a rule would do to the existing record (04 §10.3 preview).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Preview {
    /// Existing records the rule matches.
    pub records: u64,
    /// Conversations they belong to.
    pub conversations: u64,
    /// Counted on a sample and scaled up (`text` conditions on a large record).
    pub approximate: bool,
}

fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Preview {
    /// The sentence shown before saving.
    #[must_use]
    pub fn sentence(&self) -> String {
        if self.records == 0 {
            return "This rule matches no existing entries and will apply to everything new."
                .into();
        }
        let about = if self.approximate { "about " } else { "" };
        format!(
            "This rule matches {about}{} existing {} in {about}{} {} and will apply to everything new.",
            grouped(self.records),
            if self.records == 1 { "entry" } else { "entries" },
            grouped(self.conversations),
            if self.conversations == 1 {
                "conversation"
            } else {
                "conversations"
            },
        )
    }
}

/// Count what a rule matches in the existing record, without changing anything. A rule that reads
/// the text is counted on a sample of [`PREVIEW_SAMPLE`] records when there are more, and scaled up.
pub fn preview(conn: &Connection, rule: &Rule) -> Result<Preview> {
    preview_sampled(conn, rule, PREVIEW_SAMPLE)
}

/// [`preview`] with an explicit sample size.
pub fn preview_sampled(conn: &Connection, rule: &Rule, sample: u64) -> Result<Preview> {
    let (pre, args) = prefilter(conn, rule)?;
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM records r WHERE 1 = 1{pre}"),
        params_from_iter(args.iter()),
        |r| r.get(0),
    )?;
    let total = u64::try_from(total).unwrap_or(0);
    let every = if rule.needs_text() && sample > 0 && total > sample {
        total.div_ceil(sample)
    } else {
        1
    };
    let mut cache = FactsCache::default();
    let mut matched = 0u64;
    let mut convs: HashSet<String> = HashSet::new();
    let mut after = 0;
    loop {
        let (n, last) = scan_page(
            conn,
            rule,
            &mut cache,
            after,
            5_000,
            i64::try_from(every).unwrap_or(1),
            |r, hit| {
                if hit {
                    matched += 1;
                    convs.insert(r.conv.clone().unwrap_or_else(|| r.id.clone()));
                }
                Ok(())
            },
        )?;
        after = last;
        if n < 5_000 {
            break;
        }
    }
    let all_convs: i64 = conn.query_row("SELECT count(*) FROM conversations", [], |r| r.get(0))?;
    let convs = u64::try_from(convs.len()).unwrap_or(0);
    Ok(Preview {
        records: matched * every,
        conversations: if every > 1 {
            (convs * every).min(u64::try_from(all_convs).unwrap_or(0).max(convs))
        } else {
            convs
        },
        approximate: every > 1,
    })
}

/// Progress of applying a rule to the existing record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApplyProgress {
    /// Records looked at.
    pub scanned: u64,
    /// Records the rule matches.
    pub matched: u64,
    /// Records newly hidden.
    pub hidden: u64,
    /// Records newly kept from AIs.
    pub ai_excluded: u64,
    /// Chunk rows (with their vectors) removed.
    pub chunks_removed: u64,
    /// Notes marked stale because one of their sources is affected.
    pub notes_stale: u64,
    /// Other derived objects (facts, lessons, …) that cite an affected record and need a new look.
    pub rederive: u64,
    /// `records.num` of the last record looked at: where the next batch starts.
    pub last_num: i64,
    /// Nothing left to look at.
    pub done: bool,
}

impl ApplyProgress {
    /// Records this run changed (0 on a run that found nothing more to do).
    #[must_use]
    pub fn changed(&self) -> u64 {
        self.hidden + self.ai_excluded
    }

    fn add(&mut self, o: &ApplyProgress) {
        self.scanned += o.scanned;
        self.matched += o.matched;
        self.hidden += o.hidden;
        self.ai_excluded += o.ai_excluded;
        self.chunks_removed += o.chunks_removed;
        self.notes_stale += o.notes_stale;
        self.rederive += o.rederive;
        self.last_num = o.last_num;
        self.done = o.done;
    }
}

/// Apply a rule to up to `limit` existing records after `after_num` (04 §10.3, job
/// `apply_exclusion`): `hide` — and `keep-out`, which cannot unseal what is sealed — sets
/// `hidden = 1` with reason `exclusion` (the full-text index follows by trigger); `seal-only` sets
/// `ai_excluded = 1`; both remove the chunks and vectors of the record and mark the notes that cite it
/// stale. Running it again changes nothing. Must run in a write transaction; the caller stores
/// `last_num` as its checkpoint in the same transaction.
pub fn apply_batch(
    conn: &Connection,
    rule_id: &str,
    after_num: i64,
    limit: usize,
    now: i64,
) -> Result<ApplyProgress> {
    let stored = get_rule(conn, rule_id)?;
    let mut out = ApplyProgress {
        last_num: after_num,
        ..ApplyProgress::default()
    };
    if !stored.enabled {
        out.done = true;
        return Ok(out);
    }
    let rule = parse(&stored.rule).map_err(|e| Error::Invalid(e.to_string()))?;
    let hide = rule.action != Action::SealOnly;
    let mut cache = FactsCache::default();
    let mut hits: Vec<String> = Vec::new();
    let (n, last) = scan_page(conn, &rule, &mut cache, after_num, limit, 1, |r, hit| {
        if hit {
            hits.push(r.id.clone());
        }
        Ok(())
    })?;
    out.scanned = u64::try_from(n).unwrap_or(0);
    out.matched = u64::try_from(hits.len()).unwrap_or(0);
    out.last_num = last;
    out.done = n < limit;
    for id in &hits {
        link(
            conn,
            rule_id,
            id,
            if hide { "hide" } else { "seal_only" },
            now,
        )?;
        let changed = if hide {
            conn.execute(
                "UPDATE records SET hidden = 1, hidden_reason = 'exclusion' WHERE id = ?1 AND hidden = 0",
                [id],
            )?
        } else {
            conn.execute(
                "UPDATE records SET ai_excluded = 1 WHERE id = ?1 AND ai_excluded = 0",
                [id],
            )?
        };
        let chunks = conn.execute("DELETE FROM chunks WHERE record_id = ?1", [id])?;
        out.chunks_removed += u64::try_from(chunks).unwrap_or(0);
        if changed == 0 {
            continue;
        }
        if hide {
            out.hidden += 1;
        } else {
            out.ai_excluded += 1;
        }
        let stale = conn.execute(
            "UPDATE notes SET stale = 1 WHERE stale = 0 AND id IN
               (SELECT object_id FROM provenance WHERE object_type = 'note' AND record_id = ?1)",
            [id],
        )?;
        out.notes_stale += u64::try_from(stale).unwrap_or(0);
        let other: i64 = conn.query_row(
            "SELECT count(*) FROM (SELECT DISTINCT object_type, object_id FROM provenance
               WHERE record_id = ?1 AND object_type <> 'note')",
            [id],
            |r| r.get(0),
        )?;
        out.rederive += u64::try_from(other).unwrap_or(0);
    }
    Ok(out)
}

/// Queue the job that applies a rule to the existing record (type `apply_exclusion`, priority 90;
/// one per rule at a time).
pub fn enqueue_apply(conn: &Connection, rule_id: &str, now: i64) -> Result<String> {
    get_rule(conn, rule_id)?;
    jobs::enqueue(
        conn,
        "apply_exclusion",
        &json!({"rule_id": rule_id}),
        jobs::prio::PRIVACY,
        Some(&format!("apply_exclusion:{rule_id}")),
        now,
    )
}

/// Run (or resume) an `apply_exclusion` job to its end, in batches of [`APPLY_BATCH`].
pub fn run_apply_job(db: &Db, clock: &dyn Clock, job_id: &str) -> Result<ApplyProgress> {
    apply_job_steps(db, clock, job_id, APPLY_BATCH, usize::MAX)
}

/// At most `max_batches` batches of an `apply_exclusion` job. Each batch is one transaction that also
/// writes the job's checkpoint, so a stop at any point resumes at the next record; a job that is
/// paused or cancelled between batches is left alone. Returns the totals of the whole job so far.
pub fn apply_job_steps(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    batch: usize,
    max_batches: usize,
) -> Result<ApplyProgress> {
    let mut total = ApplyProgress::default();
    for _ in 0..max_batches {
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let job = jobs::get(&tx, job_id)?;
        total = serde_json::from_value(job.checkpoint.clone()).unwrap_or_default();
        if job.status != "running" || total.done {
            return Ok(total);
        }
        let rule_id = job
            .payload
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let now = clock.now_ms();
        let step = match apply_batch(&tx, &rule_id, total.last_num, batch.max(1), now) {
            Ok(s) => s,
            // the rule was removed while the job waited: nothing left to apply
            Err(Error::NotFound(_)) => ApplyProgress {
                last_num: total.last_num,
                done: true,
                ..ApplyProgress::default()
            },
            Err(e) => return Err(e),
        };
        total.add(&step);
        let detail = json!({"done": total.scanned, "matched": total.matched, "changed": total.changed(), "unit": "records"});
        let cp = serde_json::to_value(total)?;
        if total.done {
            tx.execute(
                "UPDATE exclusion_rules SET retroactive = 1, scope = 'all' WHERE id = ?1",
                [&rule_id],
            )?;
            jobs::checkpoint(&tx, job_id, 1.0, &detail, &cp, now)?;
            jobs::done(&tx, job_id, &detail, now)?;
            tx.commit()?;
            return Ok(total);
        }
        let max: i64 = tx.query_row("SELECT coalesce(max(num), 0) FROM records", [], |r| {
            r.get(0)
        })?;
        #[allow(clippy::cast_precision_loss, reason = "progress fraction")]
        let progress = if max > 0 {
            total.last_num as f64 / max as f64
        } else {
            1.0
        };
        jobs::checkpoint(&tx, job_id, progress, &detail, &cp, now)?;
        tx.commit()?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_from_meta() {
        let meta = json!({"path": "Journal/2026/day.md", "tags": ["#private", "work"], "client": "cursor", "lang": "de"});
        let f = build_facts(&FactInput {
            source_kind: "obsidian",
            source_root: Some("/Users/lena/vault/"),
            external_id: Some("n1"),
            title: Some("Day"),
            meta: &meta,
            project_path: None,
            project_name: None,
        });
        assert_eq!(f.paths, ["/Users/lena/vault/Journal/2026/day.md"]);
        assert_eq!(f.folders, ["Journal/2026"]);
        assert_eq!(f.tags, ["private", "work"]);
        assert_eq!(f.app.as_deref(), Some("cursor"));
        assert_eq!(f.lang.as_deref(), Some("de"));
        assert_eq!(f.chat.as_deref(), Some("Day"), "falls back to the title");

        let meta = json!({"cwd": "/Users/lena/code/atlas", "chat": "Familie", "folder": "/Inbox/"});
        let f = build_facts(&FactInput {
            source_kind: "claude_code",
            source_root: None,
            external_id: None,
            title: None,
            meta: &meta,
            project_path: Some("/Users/lena/code/atlas/"),
            project_name: Some("Atlas"),
        });
        assert_eq!(f.paths, ["/Users/lena/code/atlas"]);
        assert_eq!(f.projects, ["Atlas"]);
        assert_eq!(f.chat.as_deref(), Some("Familie"));
        assert_eq!(f.folders, ["Inbox"]);
    }

    #[test]
    fn preview_sentences() {
        let p = Preview {
            records: 1204,
            conversations: 37,
            approximate: false,
        };
        assert_eq!(
            p.sentence(),
            "This rule matches 1,204 existing entries in 37 conversations and will apply to everything new."
        );
        let p = Preview {
            records: 1_200_000,
            conversations: 1,
            approximate: true,
        };
        assert_eq!(
            p.sentence(),
            "This rule matches about 1,200,000 existing entries in about 1 conversation and will apply to everything new."
        );
        assert!(Preview::default()
            .sentence()
            .contains("no existing entries"));
    }

    #[test]
    fn verdict_collects_by_action() {
        let set = RuleSet::of(vec![
            ("a".into(), parse_in("source:whatsapp", None).unwrap()),
            ("b".into(), parse_in("hide: speaker:other", None).unwrap()),
            (
                "c".into(),
                parse_in("seal-only: text:befund", None).unwrap(),
            ),
        ]);
        assert!(set.needs_text());
        let conv = ConvFacts {
            source: "telegram".into(),
            ..ConvFacts::default()
        };
        let v = set.judge(&Candidate {
            conv: &conv,
            speaker: "other",
            sender: None,
            text: "Der Befund ist da",
            at_ms: None,
            tags: &[],
            app: None,
            lang: None,
        });
        assert_eq!(v.keep_out, Vec::<String>::new());
        assert_eq!(v.hide, ["b"]);
        assert_eq!(v.seal_only, ["c"]);
        assert!(!v.is_clear());
    }
}
