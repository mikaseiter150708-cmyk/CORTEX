//! Special tools: `check_resume` (07 §2.8.8) and the Range tools `bridges` / `range` (19 §4).

use super::common::{self, Rec};
use crate::ctx::{day, time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use rusqlite::params_from_iter;
use serde_json::{json, Value};

fn resume_text(cx: &Ctx<'_>, args: &Value) -> ToolResult<String> {
    if let Some(t) = args.s("text") {
        return Ok(t.to_string());
    }
    let (bytes, name) = if let Some(f) = args.s("file") {
        let p = crate::paths::allowed(f, cx.env.home())?;
        (
            std::fs::read(&p).map_err(|_| ToolError::not_found(f))?,
            f.to_string(),
        )
    } else {
        use base64::Engine;
        let b = base64::engine::general_purpose::STANDARD
            .decode(args.s("content_base64").unwrap_or(""))
            .map_err(|_| ToolError::invalid("/content_base64", "not base64"))?;
        if b.len() > 25 * 1024 * 1024 {
            return Err(ToolError::invalid("/content_base64", "at most 25 MB"));
        }
        (b, args.s("filename").unwrap_or("").to_string())
    };
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "md" | "txt" | "markdown" | "" => String::from_utf8(bytes)
            .map_err(|_| ToolError::invalid("/file", "the file is not UTF-8 text")),
        _ => Err(
            ToolError::invalid("/file", "this version reads CVs as Markdown or plain text")
                .hint("Paste the CV as text, or save it as .md / .txt."),
        ),
    }
}

/// `check_resume`: every line or bullet is a claim, checked against the record. The CV itself is
/// not imported.
pub fn check_resume(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let text = resume_text(cx, args)?;
    let conn = cx.reader()?;
    let claims: Vec<String> = text
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['-', '*', '•', '#', ' '])
                .trim()
                .to_string()
        })
        .filter(|l| l.split_whitespace().count() >= 3)
        .take(100)
        .collect();
    let mut items = Vec::new();
    let (mut backed, mut thin, mut unbacked) = (0, 0, 0);
    let mut withheld = 0;
    for c in &claims {
        let ws = common::words(c);
        let raw = ws
            .iter()
            .map(|w| format!("\"{w}\""))
            .collect::<Vec<_>>()
            .join(" OR ");
        let hits: Vec<Rec> = if raw.is_empty() {
            Vec::new()
        } else {
            let mut st = conn.prepare(&format!(
                "SELECT {} FROM fts_records f JOIN records r ON r.num = f.rowid JOIN sources s ON s.id = r.source_id
                  WHERE fts_records MATCH ?1 AND {} ORDER BY bm25(fts_records) LIMIT 5",
                common::REC_COLS,
                cx.access.records("r")
            ))?;
            let rows = st.query_map([raw], common::rec)?;
            rows.collect::<Result<_, _>>()?
        };
        let human = hits.iter().any(|h| h.author == "human");
        let status = if hits.len() >= 2 && human {
            backed += 1;
            "backed"
        } else if hits.is_empty() {
            unbacked += 1;
            "unbacked"
        } else {
            thin += 1;
            "thin"
        };
        let earliest = hits.iter().map(|h| h.created_at).min();
        let provable = hits.iter().map(|h| h.sealed_at).min();
        items.push(json!({"claim": c, "status": status,
            "evidence": hits.iter().map(|h| h.citation(&cx.access, 200, &mut withheld)).collect::<Vec<_>>(),
            "earliest": earliest.map(day), "provable_since": provable.map(time)}));
    }
    let mut missing = Vec::new();
    if args.b("suggest_missing", true) {
        let mut st = conn.prepare(&format!(
            "SELECT p.name, count(*) FROM records r JOIN projects p ON p.id = r.project_id WHERE {} GROUP BY p.id ORDER BY 2 DESC LIMIT 10",
            cx.access.records("r")
        ))?;
        let rows: Vec<(String, i64)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let lower = text.to_lowercase();
        for (name, n) in rows {
            if !lower.contains(&name.to_lowercase()) && n >= 5 {
                missing.push(json!({"topic": name, "evidence": [], "entries": n}));
            }
        }
    }
    if args.b("show_in_window", false) && cx.client.ui_control {
        cx.env.emit("ui.command", json!({"command": "check_resume", "params": {"claims": items.len()}, "client": cx.client.slug}));
    }
    let lines: Vec<String> = items
        .iter()
        .map(|i| {
            format!(
                "- [{}] {}",
                i["status"].as_str().unwrap_or(""),
                i["claim"].as_str().unwrap_or("")
            )
        })
        .collect();
    let v = json!({"items": items, "missing_from_resume": missing, "summary": {"backed": backed, "thin": thin, "unbacked": unbacked}});
    Ok(Out::new(
        v,
        format!(
            "{backed} backed, {thin} thin, {unbacked} unbacked\n{}",
            lines.join("\n")
        ),
    ))
}

/// `bridges(topic?)` (19 §4): notes, directions or conversations that connect fields, with the
/// evidence from each field. Answers from the `bridges` table (filled by the Range detector).
pub fn bridges(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let limit = args.i("limit", 20);
    let ws = common::words(args.s("topic").unwrap_or(""));
    let (m, a) = common::like_any(
        &["coalesce(b.idea, '')", "coalesce(b.fields_json, '')"],
        &ws,
    );
    let mut st = conn.prepare(&format!(
        "SELECT b.id, coalesce(b.object_type, b.a_type), coalesce(b.object_id, b.a_id), b.fields_json, coalesce(b.strength, b.score, 0),
                coalesce(b.first_at, b.created_at), b.idea, b.a_type, b.a_id, b.c_type, b.c_id
           FROM bridges b WHERE {m} AND b.status <> 'not_useful' ORDER BY coalesce(b.strength, b.score, 0) DESC LIMIT {}",
        limit * 4
    ))?;
    type Row = (
        String,
        String,
        String,
        Option<String>,
        f64,
        i64,
        Option<String>,
        String,
        String,
        String,
        String,
    );
    let rows: Vec<Row> = st
        .query_map(params_from_iter(a.iter()), |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    let mut withheld = 0;
    for (id, oty, oid, fields, strength, first, idea, aty, aid, cty, cid) in rows {
        // evidence: the records at both ends and the records the object was derived from
        let mut recs: Vec<String> = Vec::new();
        for (t, i) in [
            (aty.as_str(), aid.as_str()),
            (cty.as_str(), cid.as_str()),
            (oty.as_str(), oid.as_str()),
        ] {
            if t == "record" {
                recs.push(i.to_string());
            } else {
                let mut st = conn.prepare_cached(
                    "SELECT record_id FROM provenance WHERE object_id = ?1 LIMIT 3",
                )?;
                let r: Vec<String> = st.query_map([i], |r| r.get(0))?.collect::<Result<_, _>>()?;
                recs.extend(r);
            }
        }
        recs.sort();
        recs.dedup();
        let mut evidence = Vec::new();
        let mut blocked = false;
        for r in &recs {
            match conn.query_row(
                &format!("SELECT {} FROM records r JOIN sources s ON s.id = r.source_id WHERE r.id = ?1 AND {}", common::REC_COLS, cx.access.records("r")),
                [r],
                common::rec,
            ) {
                Ok(rec) => evidence.push(rec.citation(&cx.access, 200, &mut withheld)),
                Err(rusqlite::Error::QueryReturnedNoRows) => blocked = true,
                Err(e) => return Err(e.into()),
            }
        }
        if blocked && evidence.is_empty() {
            continue;
        }
        let fields: Value = fields
            .and_then(|f| serde_json::from_str(&f).ok())
            .unwrap_or_else(|| json!([]));
        out.push(json!({"ref": id, "object": {"type": oty, "ref": oid}, "fields": fields, "strength": strength,
                        "first_at": time(first), "idea": idea, "evidence": evidence}));
        if out.len() >= usize::try_from(limit).unwrap_or(20) {
            break;
        }
    }
    let text = if out.is_empty() {
        "No bridges between fields yet.".into()
    } else {
        out.iter()
            .map(|b| {
                format!(
                    "- {} ↔ {} [{}]",
                    b["fields"],
                    b["idea"].as_str().unwrap_or(""),
                    b["object"]["ref"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Out::new(json!({"bridges": out}), text))
}

/// `range(period)` (19 §1, §4): active fields (≥ 1 % of the entries of the period) and the
/// normalised Shannon entropy of the spread, from `record_fields`.
pub fn range(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let p = args.get("period").cloned().unwrap_or_else(|| json!({}));
    let (a, b, resolved) = crate::ctx::period(p.s("from"), p.s("to"), cx.now(), "/period")?;
    let col = if p.s("basis") == Some("sealed") {
        "r.sealed_at"
    } else {
        "r.created_at"
    };
    let mut st = conn.prepare(&format!(
        "SELECT f.name, sum(rf.weight), count(DISTINCT r.id) FROM record_fields rf JOIN fields f ON f.id = rf.field_id
           JOIN records r ON r.id = rf.record_id WHERE {} AND {col} >= ?1 AND {col} < ?2 GROUP BY f.id ORDER BY 2 DESC",
        cx.access.records("r")
    ))?;
    let rows: Vec<(String, f64, i64)> = st
        .query_map([a.unwrap_or(i64::MIN), b.unwrap_or(i64::MAX)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let total: f64 = rows.iter().map(|r| r.1).sum();
    let entries: i64 = conn.query_row(
        &format!("SELECT count(DISTINCT rf.record_id) FROM record_fields rf JOIN records r ON r.id = rf.record_id WHERE {} AND {col} >= ?1 AND {col} < ?2", cx.access.records("r")),
        [a.unwrap_or(i64::MIN), b.unwrap_or(i64::MAX)],
        |r| r.get(0),
    )?;
    let mut fields = Vec::new();
    let mut active = 0;
    let mut h = 0.0;
    for (name, w, n) in &rows {
        let share = if total > 0.0 { w / total } else { 0.0 };
        if share >= 0.01 {
            active += 1;
        }
        if share > 0.0 {
            h -= share * share.ln();
        }
        fields.push(json!({"field": name, "share": share, "entries": n}));
    }
    #[allow(clippy::cast_precision_loss, reason = "number of fields")]
    let entropy = if rows.len() > 1 {
        h / (rows.len() as f64).ln()
    } else {
        0.0
    };
    let text = if rows.is_empty() {
        "No fields classified in this period yet.".to_string()
    } else {
        format!(
            "You think across {active} fields (spread {:.2}). Widest: {}.",
            entropy,
            fields
                .iter()
                .take(5)
                .map(|f| format!(
                    "{} {:.0} %",
                    f["field"].as_str().unwrap_or(""),
                    f["share"].as_f64().unwrap_or(0.0) * 100.0
                ))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Ok(Out::new(
        json!({"resolved_period": resolved, "fields": fields, "active_fields": active, "entropy": entropy, "total": entries}),
        text,
    ))
}

/// `usage_summary(period)` (12 §7): tokens, cost and the estimate status of a period from
/// `ai_usage` and `recall_log`, each figure with its source. Counts only, no record content.
pub fn usage_summary(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let period = args.s("period").unwrap_or("today");
    let v =
        cortex_core::pulse::usage_summary(&conn, period, cx.now(), &jiff::tz::TimeZone::system())?;
    let text = v["text"].as_str().unwrap_or_default().to_string();
    Ok(Out::new(v, text))
}

// ---- Learn (spec/15 A7): make_cards, due_cards, review_stats ----

fn learn_env(conn: &rusqlite::Connection, now: i64) -> ToolResult<cortex_core::learn::Env> {
    Ok(cortex_core::learn::Env::load(
        conn,
        now,
        &jiff::tz::TimeZone::system(),
    )?)
}

/// `make_cards(source, deck, count?)` (15 A7): card proposals from a note, lesson, highlight,
/// entity, record or conversation, each with its evidence quote. Only proposals: nothing is due
/// before the person accepts it in Review (15 test 13, 17).
pub fn make_cards(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let source = args.s("source").unwrap_or_default().to_string();
    let deck = args.s("deck").unwrap_or_default().to_string();
    let count = usize::try_from(args.i("count", 5)).unwrap_or(5);
    let now = cx.now();
    let made = cx.write(|conn| {
        let e = learn_env(conn, now)?;
        Ok(cortex_core::learn::suggest::make_cards(
            conn, &e, &source, &deck, count, false, None,
        )?)
    })?;
    let text = format!(
        "{} card proposal(s) waiting in Review for the user to accept{}{}.",
        made.proposals.len(),
        if made.merges.is_empty() {
            String::new()
        } else {
            format!(
                ", {} of them as a merge with an existing card",
                made.merges.len()
            )
        },
        if made.dropped.is_empty() {
            String::new()
        } else {
            format!("; {} dropped by the quality rules", made.dropped.len())
        }
    );
    let links = made.proposals.clone();
    Ok(Out::new(
        json!({
            "proposals": made.proposals,
            "merges": made.merges,
            "dropped": made.dropped,
            "seen_before": made.seen_before,
            "accepted": false,
            "text": text,
        }),
        text,
    )
    .links(links))
}

/// `due_cards(deck?)` (15 A7): what is due today per deck, and the due cards with their front and
/// how well they are remembered.
pub fn due_cards(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    use cortex_core::learn::{search, store};
    let conn = cx.reader()?;
    let e = learn_env(&conn, cx.now())?;
    let deck = args.s("deck").map(str::trim).filter(|d| !d.is_empty());
    let q = match deck {
        Some(d) => format!("deck:\"{}\" is:due -is:suspended", d.replace('"', "")),
        None => "is:due -is:suspended".to_string(),
    };
    if let Some(d) = deck {
        if store::deck_by_name(&conn, d)?.is_none() {
            return Err(ToolError::not_found(d));
        }
    }
    let ids = search::find_cards(&conn, &e, &q)?;
    let params = cortex_core::learn::fsrs::Params::default();
    let mut cards = Vec::new();
    for id in ids.iter().take(50) {
        let c = store::card(&conn, id)?;
        let (deck_name, front): (String, String) = conn.query_row(
            "SELECT d.name, json_extract(n.fields_json, '$[0]') FROM card_notes n JOIN decks d ON d.id = n.deck_id WHERE n.id = ?1",
            [&c.note_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        #[allow(clippy::cast_precision_loss, reason = "days")]
        let r = match (c.sched.stability, c.sched.last_review_at) {
            (Some(s), Some(l)) => {
                let t = (e.days.day_of(e.now) - e.days.day_of(l)).max(0) as f64;
                Some((params.retrievability(t, s) * 1000.0).round() / 1000.0)
            }
            _ => None,
        };
        cards.push(json!({
            "id": id, "deck": deck_name,
            "front": cortex_core::learn::template::strip_html(&front).chars().take(160).collect::<String>(),
            "state": c.sched.state, "due": c.sched.due_at.map(time),
            "stability_days": c.sched.stability.map(|s| (s * 10.0).round() / 10.0),
            "retrievability": r, "lapses": c.sched.lapses,
        }));
    }
    let mut decks = Vec::new();
    for d in store::list_decks(&conn, &e)? {
        if d.parent_id.is_none() && (deck.is_none() || deck == Some(d.name.as_str())) {
            decks.push(json!({"name": d.name, "new": d.new_count, "learn": d.learn_count, "review": d.review_count}));
        }
    }
    let text = format!(
        "{} card(s) due{}{}",
        ids.len(),
        deck.map(|d| format!(" in {d}")).unwrap_or_default(),
        if ids.is_empty() {
            ".".to_string()
        } else {
            format!(
                "; weakest first: {}.",
                cards
                    .iter()
                    .filter_map(|c| c["front"].as_str())
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" · ")
            )
        }
    );
    Ok(Out::new(
        json!({"total": ids.len(), "decks": decks, "cards": cards, "text": text}),
        text,
    ))
}

/// `review_stats(period)` (15 A7): retention, answers and the weakest deck of a period.
pub fn review_stats(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let e = learn_env(&conn, cx.now())?;
    let period = args.s("period").unwrap_or("month");
    let days = match period {
        "today" => 1,
        "week" => 7,
        "month" => 30,
        "year" => 365,
        _ => return Err(ToolError::invalid("/period", "today, week, month or year")),
    };
    let s = cortex_core::learn::stats::stats(&conn, &e, days)?;
    let text = s.text.clone();
    Ok(Out::new(
        json!({
            "period": period,
            "retention": s.retention,
            "reviews": s.reviews,
            "today": s.today,
            "decks": s.decks,
            "weakest": s.decks.first().map(|d| d.deck.clone()),
            "due_today": s.forecast.first().copied().unwrap_or(0),
            "streak": s.streak,
            "text": text,
        }),
        text,
    ))
}
