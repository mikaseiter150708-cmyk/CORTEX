//! Machine-authored entries of an agent (07 §0 rule 4): every write through a door is a record with
//! `author = machine`, `source = mcp`, the client's name as speaker and in `meta.client`, sealed at
//! once. No parameter of any door can make it `human`.

use crate::ctx::Ctx;
use crate::error::{ToolError, ToolResult};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// A stored entry.
#[derive(Debug, Clone)]
pub struct Stored {
    /// `rec_…`
    pub id: String,
    /// Ledger seq.
    pub seq: Option<i64>,
    /// `sealed_at`.
    pub sealed_at: i64,
    /// Same text remembered by this client in the last 24 h.
    pub duplicate_of: Option<String>,
    /// `[{type, count}]` of replaced secrets.
    pub redacted: Vec<Value>,
}

fn conversation_key(cx: &Ctx<'_>) -> String {
    format!("mcp:{}", cx.client.slug)
}

/// Store `text` as a machine entry of the calling client. `space` = `None` is Unsorted.
#[allow(clippy::too_many_arguments, reason = "one entry with its placement")]
pub fn store(
    cx: &Ctx<'_>,
    tx: &Connection,
    text: &str,
    kind: Option<&str>,
    space: Option<&str>,
    project: Option<&str>,
    dedupe: bool,
    extra_meta: &Value,
) -> ToolResult<Stored> {
    let now = cx.now();
    let sha = hex::encode(Sha256::digest(text.trim().as_bytes()));
    if dedupe {
        let dup: Option<String> = tx
            .query_row(
                "SELECT id FROM records WHERE client_id = ?1 AND json_extract(meta, '$.input_sha') = ?2
                   AND created_at > ?3 AND is_current = 1 ORDER BY num DESC LIMIT 1",
                params![cx.client.id, sha, now - 24 * 3600 * 1000],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(d) = dup {
            let (seq, sealed): (Option<i64>, i64) = tx.query_row(
                "SELECT ledger_seq, sealed_at FROM records WHERE id = ?1",
                [&d],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            return Ok(Stored {
                id: d.clone(),
                seq,
                sealed_at: sealed,
                duplicate_of: Some(d),
                redacted: Vec::new(),
            });
        }
    }
    let ledger = Ledger::load(tx, cx.env.clock())?;
    let src = cortex_core::record::ensure_source(tx, "mcp", "AI agents", None, now)?;
    let mut meta = json!({"client": cx.client.slug, "via": cx.surface, "input_sha": sha});
    if let Value::Object(m) = extra_meta {
        for (k, v) in m {
            meta[k] = v.clone();
        }
    }
    // `cli-human`: the person at an interactive terminal (07 §4.1); everyone else writes as machine
    let (speaker, author) = if cx.surface == "cli-human" {
        ("user", "human")
    } else {
        ("machine", "machine")
    };
    let msg = NormMessage {
        external_id: cortex_core::ids::new_id("mcp"),
        speaker: speaker.into(),
        author: author.into(),
        display_name: Some(cx.client.display_name.clone()),
        text: text.to_string(),
        kind_hint: kind.map(str::to_string),
        meta,
        ..NormMessage::default()
    };
    let conv = NormConversation {
        external_id: conversation_key(cx),
        title: Some(format!("From {}", cx.client.display_name)),
        ..NormConversation::default()
    };
    let st = store_batch(
        tx,
        &ledger,
        &src,
        "mcp",
        "capture",
        &conv,
        &[msg],
        Capture::Live,
    )?;
    if st.excluded > 0 {
        return Err(ToolError::new(
            "WRITE_FORBIDDEN",
            "an exclusion rule of the user keeps this text out of the record",
        ));
    }
    let id = st.ids.first().cloned().ok_or_else(|| {
        ToolError::invalid(
            "/text",
            "nothing is left of the text after secrets were removed",
        )
    })?;
    tx.execute(
        "UPDATE records SET client_id = ?2, space_id = ?3, project_id = COALESCE(?4, project_id) WHERE id = ?1",
        params![id, cx.client.id, space, project],
    )?;
    let (seq, sealed): (Option<i64>, i64) = tx.query_row(
        "SELECT ledger_seq, sealed_at FROM records WHERE id = ?1",
        [&id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut st2 = tx.prepare(
        "SELECT secret_type, count(*) FROM redactions WHERE record_id = ?1 GROUP BY secret_type",
    )?;
    let redacted: Vec<Value> = st2
        .query_map([&id], |r| {
            Ok(json!({"type": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?}))
        })?
        .collect::<Result<_, _>>()?;
    if redacted.iter().any(|_| true) {
        let left: String = tx.query_row("SELECT text FROM records WHERE id = ?1", [&id], |r| {
            r.get(0)
        })?;
        let stripped: String = left
            .split('\u{2039}')
            .map(|p| p.split_once('\u{203a}').map_or(p, |x| x.1))
            .collect();
        if stripped.trim().is_empty() {
            return Err(ToolError::invalid(
                "/text",
                "the text holds only secrets; nothing was stored",
            ));
        }
    }
    Ok(Stored {
        id,
        seq,
        sealed_at: sealed,
        duplicate_of: None,
        redacted,
    })
}

/// A new dated version of a record this client wrote itself (ledger `amend`). Returns
/// `(new id, new seq, previous seq)`.
pub fn amend_own(
    cx: &Ctx<'_>,
    tx: &Connection,
    record: &str,
    text: &str,
    reason: Option<&str>,
) -> ToolResult<(String, Option<i64>, Option<i64>)> {
    amend_record(cx, tx, record, text, reason, false)
}

/// Is the caller the person (07 §2.8.4 `edit_entry`: "Talk-to-it in der App … dort ist der Mensch
/// selbst der Auslöser"): the window's own AI (`app`, only the window holds the token) or the person
/// at an interactive terminal (`cli-human`, 07 §4.1). Agents are `mcp` or `cli`.
#[must_use]
pub fn by_the_person(cx: &Ctx<'_>) -> bool {
    cx.surface == "app" || cx.surface == "cli-human"
}

/// A new dated version of `record` with `text` (op `amend`, the original stays). `as_person`: the
/// person corrects her own words (Talk to it, 06 §2 "Eintrag korrigiert … `human`"): the version
/// stays in the entry's own source and conversation with its speaker and `author = human`; else
/// an agent amends its own machine entry.
pub fn amend_record(
    cx: &Ctx<'_>,
    tx: &Connection,
    record: &str,
    text: &str,
    reason: Option<&str>,
    as_person: bool,
) -> ToolResult<(String, Option<i64>, Option<i64>)> {
    #[allow(clippy::type_complexity, reason = "one row of the entry and its conversation")]
    let (ext, conv_ext, prev_seq, kind, meta, speaker, src_id, src_kind, conv_key): (
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<String>,
        String,
        String,
        String,
        String,
        Option<String>,
    ) = tx.query_row(
        "SELECT r.external_id, c.external_id, r.ledger_seq, r.kind, r.meta, r.speaker, r.source_id, s.kind, c.conv_key
           FROM records r JOIN sources s ON s.id = r.source_id LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE r.id = ?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
    )?;
    let (Some(ext), Some(conv_ext)) = (ext, conv_ext) else {
        return Err(ToolError::new(
            "WRITE_FORBIDDEN",
            "this entry cannot be amended",
        ));
    };
    let ledger = Ledger::load(tx, cx.env.clock())?;
    // the person's version stays where the entry is (its source and conversation: `conv_key` is
    // `<family>:<external_id>`); an agent's goes to the agents' source
    let (src, family) = if as_person {
        let family = conv_key
            .as_deref()
            .and_then(|k| k.strip_suffix(&format!(":{conv_ext}")))
            .unwrap_or("capture")
            .to_string();
        (src_id, family)
    } else {
        (
            cortex_core::record::ensure_source(tx, "mcp", "AI agents", None, cx.now())?,
            "capture".to_string(),
        )
    };
    let src_kind = if as_person {
        src_kind
    } else {
        "mcp".to_string()
    };
    let mut m: Value = serde_json::from_str(&meta).unwrap_or_else(|_| json!({}));
    m["input_sha"] = json!(hex::encode(Sha256::digest(text.trim().as_bytes())));
    if let Some(r) = reason {
        m["amend_reason"] = json!(r);
    }
    let version: i64 = tx.query_row(
        "SELECT version_no FROM records WHERE id = ?1",
        [record],
        |r| r.get(0),
    )?;
    let marker = format!(
        "v{}:{}",
        version + 1,
        &hex::encode(Sha256::digest(text.as_bytes()))[..16]
    );
    // `records.external_id` is `<message id>#<part>` (04 §6.1)
    let (base, part) = ext
        .rsplit_once('#')
        .map_or((ext.as_str(), 0), |(b, p)| (b, p.parse().unwrap_or(0)));
    let msg = NormMessage {
        external_id: base.to_string(),
        part,
        dedupe_extra: Some(marker),
        speaker: if as_person { speaker } else { "machine".into() },
        author: if as_person { "human" } else { "machine" }.into(),
        display_name: if as_person {
            None
        } else {
            Some(cx.client.display_name.clone())
        },
        text: text.to_string(),
        kind_hint: kind,
        meta: m,
        ..NormMessage::default()
    };
    let conv = NormConversation {
        external_id: conv_ext,
        ..NormConversation::default()
    };
    let st = store_batch(
        tx,
        &ledger,
        &src,
        &src_kind,
        &family,
        &conv,
        &[msg],
        Capture::Live,
    )?;
    if st.versions == 0 {
        return Err(ToolError::new("CONFLICT", "the text is unchanged"));
    }
    let id = st
        .ids
        .first()
        .cloned()
        .ok_or_else(|| ToolError::new("CONFLICT", "the text is unchanged"))?;
    if as_person {
        tx.execute(
            "UPDATE records SET space_id = (SELECT space_id FROM records WHERE id = ?2),
               project_id = (SELECT project_id FROM records WHERE id = ?2) WHERE id = ?1",
            params![id, record],
        )?;
    } else {
        tx.execute(
            "UPDATE records SET client_id = ?2, space_id = (SELECT space_id FROM records WHERE id = ?3),
               project_id = (SELECT project_id FROM records WHERE id = ?3) WHERE id = ?1",
            params![id, cx.client.id, record],
        )?;
    }
    let seq: Option<i64> =
        tx.query_row("SELECT ledger_seq FROM records WHERE id = ?1", [&id], |r| {
            r.get(0)
        })?;
    Ok((id, seq, prev_seq))
}

/// Object type of a reference by its prefix (for `links`).
#[must_use]
pub fn type_of(r: &str) -> Option<&'static str> {
    let p = r.split('_').next()?;
    Some(match p {
        "rec" => "record",
        "conv" => "conversation",
        "note" => "note",
        "les" => "lesson",
        "pref" => "preference",
        "dec" => "decision",
        "dir" => "direction",
        "dead" => "dead_end",
        "ent" => "entity",
        "fact" => "fact",
        "prj" | "proj" => "project",
        "out" => "outcome",
        _ => return None,
    })
}

/// A `relates_to` link from an entry to each named object.
pub fn link_about(
    cx: &Ctx<'_>,
    tx: &Connection,
    from: &str,
    about: &[String],
) -> ToolResult<usize> {
    let mut n = 0;
    for a in about {
        let Some(t) = type_of(a) else {
            return Err(ToolError::invalid(
                "/about",
                format!("{a} is not an object reference"),
            ));
        };
        n += tx.execute(
            "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, origin, created_at, created_by)
             VALUES (?1, 'record', ?2, ?3, ?4, 'relates_to', 'derived', ?5, ?6)",
            params![cortex_core::ids::new_id("link"), from, t, a, cx.now(), cx.client.actor()],
        )?;
    }
    Ok(n)
}
