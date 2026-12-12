//! Phase 5 acceptance for the ANSWERS 6.1–6.9 (spec 10 "gegen SQL-Referenzabfragen geprüft"): a record
//! made from the invented demo corpus, its canvas snapshot and answers data as the page reads them, and
//! every number of the nine answers computed straight from SQL. The page's views (`app/src/canvas/
//! answers/*`) are run against the same files by `answers.reference.test.ts` and must give the same
//! numbers.
//!
//! The files live in `app/src/canvas/answers/fixture/` (`data.json`: snapshot and local days in base64,
//! the Returns topics; `ref.json`: the SQL numbers). This test checks that `ref.json` there is what
//! SQL says about the record the snapshot was made from; `CORTEX_WRITE_ANSWERS_FIXTURE=1` writes them
//! anew (after a change of the snapshot format or the rules).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::cast_possible_wrap,
    clippy::similar_names,
    clippy::items_after_statements,
    reason = "test: SQL rows read into short tuples"
)]

use cortex_core::answers;
use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ids::new_id;
use cortex_core::ingest::demo;
use cortex_core::ledger::Ledger;
use cortex_core::viz;
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

const DAY: i64 = 86_400_000;
/// The name of the group of entries without a space: never an answer's hero (D-061).
const UNSORTED: &str = "Not in a space";
const VIS: &str = "FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
                    LEFT JOIN spaces sp ON sp.id = r.space_id
                   WHERE r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0";

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/canvas/answers/fixture")
}

/// The record: demo corpus (3,000 entries over nine months), then spaces, kinds and entities as the
/// later jobs would leave them (from the corpus's own truth lines and fixed keywords).
fn record(dir: &std::path::Path) -> Db {
    let db = Db::open(&dir.join("cortex.db"), &[7u8; 32]).unwrap();
    // sealed after the corpus's last day: its claimed times are in the past
    let clock = TestClock::new(1_796_083_200_000, 10); // 2026-12-01
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_ANSWERS", None)
            .unwrap();
    }
    let corpus = cortex_demo::generate(&cortex_demo::Config {
        seed: 20_261_202,
        records: 3_000,
        conversations: 120,
    })
    .unwrap();
    let path = dir.join("corpus.ndjson");
    std::fs::write(&path, &corpus.bytes).unwrap();
    demo::install(&db, &clock, &path, usize::MAX).unwrap();
    let w = db.writer();
    enrich(&w, &corpus.bytes);
    // one entry hidden and one "Not mine" conversation: neither may count anywhere
    w.execute_batch(
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE num = 5;
         UPDATE conversations SET not_mine = 1, not_mine_at = 1 WHERE rowid = 3;",
    )
    .unwrap();
    drop(w);
    db
}

/// Spaces, kinds and entities as the later jobs would leave them: the corpus's spaces and project
/// spaces, every entry's kind from the corpus's truth line, fixed words of the corpus as entities.
fn enrich(w: &Connection, corpus: &[u8]) {
    let mut space_of_project: HashMap<String, String> = HashMap::new();
    let mut kind_of: Vec<(String, String)> = Vec::new();
    let mut n = 0;
    for line in corpus.split(|b| *b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        match v["$type"].as_str() {
            Some("space") => {
                n += 1;
                // a space of the same slug (made by `seed_views` before) is reused
                w.execute(
                    "INSERT OR IGNORE INTO spaces(id, name, slug, color, sort, created_by, created_at)
                     VALUES (?1, ?2, ?3, '#88AAFF', ?4, 'test', 0)",
                    params![
                        new_id("spc"),
                        v["name"].as_str().unwrap(),
                        v["key"].as_str().unwrap(),
                        n
                    ],
                )
                .unwrap();
            }
            Some("project") => {
                let Some(path) = v["path"].as_str() else {
                    continue;
                };
                space_of_project.insert(
                    path.to_string(),
                    v["space"].as_str().unwrap_or_default().to_string(),
                );
            }
            Some("record") => {
                if let Some(k) = v["truth"]["kind"].as_str() {
                    kind_of.push((v["id"].as_str().unwrap().to_string(), k.to_string()));
                }
            }
            _ => {}
        }
    }
    for (path, space) in &space_of_project {
        w.execute(
            "UPDATE projects SET space_id = (SELECT id FROM spaces WHERE slug = ?2) WHERE path = ?1",
            params![path, space],
        )
        .unwrap();
    }
    // spaces of the entries: the project's, else the conversation's (the corpus's own), every 17th
    // entry without one (unsorted entries exist in every record)
    w.execute_batch(
        "UPDATE records SET space_id = (SELECT p.space_id FROM projects p WHERE p.id = records.project_id)
          WHERE project_id IS NOT NULL;
         UPDATE records SET space_id = (SELECT s.id FROM conversations c JOIN spaces s
                                         ON s.slug = json_extract(c.meta, '$.space')
                                        WHERE c.id = records.conversation_id)
          WHERE space_id IS NULL;
         UPDATE records SET space_id = NULL WHERE num % 17 = 0;",
    )
    .unwrap();
    {
        let mut st = w
            .prepare("UPDATE records SET kind = ?2 WHERE external_id = ?1")
            .unwrap();
        for (id, k) in &kind_of {
            st.execute(params![id, k]).unwrap();
        }
    }
    // entities: fixed words of the corpus, mentioned wherever an entry contains them
    for word in [
        "ending",
        "invoice",
        "garden",
        "chapter seven",
        "pricing",
        "deadline",
        "sync",
        "grant",
        "Jonas Keller",
        "salt mine",
        "kitchen",
        "zzz-never",
    ] {
        let id = new_id("ent");
        w.execute(
            "INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at)
             VALUES (?1, 'project', ?2, lower(?2), 'test', 0, 0)",
            params![id, word],
        )
        .unwrap();
        w.execute(
            "INSERT INTO entity_mentions(entity_id, record_id, start_char, created_at)
             SELECT ?1, id, instr(lower(text), lower(?2)), created_at FROM records
              WHERE instr(lower(text), lower(?2)) > 0",
            params![id, word],
        )
        .unwrap();
    }
}

fn rows<T>(c: &Connection, sql: &str, f: impl Fn(&rusqlite::Row<'_>) -> T) -> Vec<T> {
    let mut st = c.prepare(sql).unwrap();
    st.query_map([], |r| Ok(f(r)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// Largest value, ties by name (09 §6.0).
fn argmax<'a>(xs: impl Iterator<Item = (&'a str, f64)>) -> Option<(&'a str, f64)> {
    let mut best: Option<(&str, f64)> = None;
    for (name, v) in xs {
        best = match best {
            None => Some((name, v)),
            Some((bn, bv)) if v > bv || (v == bv && name < bn) => Some((name, v)),
            b => b,
        };
    }
    best
}

fn round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// Gaussian smoothing as the views do it: weights within 3σ, normalised over the part inside.
fn smooth(v: &[f64], sigma: f64) -> Vec<f64> {
    let r = (sigma * 3.0).ceil() as i64;
    let n = v.len() as i64;
    (0..n)
        .map(|i| {
            let (mut s, mut ws) = (0.0, 0.0);
            for k in -r..=r {
                let j = i + k;
                if j < 0 || j >= n {
                    continue;
                }
                let w = (-((k * k) as f64) / (2.0 * sigma * sigma)).exp();
                s += v[j as usize] * w;
                ws += w;
            }
            if ws > 0.0 {
                s / ws
            } else {
                0.0
            }
        })
        .collect()
}

fn month_of(day: i64) -> i64 {
    let d = jiff::civil::Date::new(1970, 1, 1)
        .unwrap()
        .checked_add(jiff::Span::new().days(day))
        .unwrap();
    i64::from(d.month()) - 1
}

/// Every number of the nine answers, from SQL.
fn reference(c: &Connection, now: i64) -> Value {
    let mut out = Map::new();
    out.insert("now".into(), json!(now));

    // --- 6.1 Stream ---------------------------------------------------------------------------
    let a = now - 30 * DAY;
    let p = now - 60 * DAY;
    let st = rows(
        c,
        &format!(
            "SELECT COALESCE(sp.name, 'Not in a space'),
                    SUM(r.created_at >= {a} AND r.created_at <= {now}),
                    SUM(r.created_at >= {p} AND r.created_at < {a}), COUNT(*)
               {VIS} GROUP BY 1"
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, i64>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
                r.get::<_, i64>(3).unwrap(),
            )
        },
    );
    let total: i64 = st.iter().map(|x| x.1).sum();
    let mut stream = Map::new();
    // "Not in a space" is never an answer's hero (D-061)
    let (top, cur) = argmax(
        st.iter()
            .filter(|x| x.0 != UNSORTED)
            .map(|x| (x.0.as_str(), x.1 as f64)),
    )
    .unwrap();
    stream.insert("space".into(), json!(top));
    stream.insert("n".into(), json!(cur as i64));
    stream.insert("total".into(), json!(total));
    stream.insert("pct".into(), json!(round(100.0 * cur / total as f64)));
    if let Some((name, _)) = argmax(
        st.iter()
            .filter(|x| x.0 != UNSORTED && x.1 + x.2 >= 20 && x.2 > 0)
            .map(|x| (x.0.as_str(), x.1 as f64 / x.2 as f64)),
    ) {
        let x = st.iter().find(|x| x.0 == name).unwrap();
        if x.1 > x.2 {
            stream.insert("space2".into(), json!(name));
            stream.insert(
                "rise".into(),
                json!(round(100.0 * (x.1 as f64 / x.2 as f64 - 1.0))),
            );
        }
    }
    out.insert("stream".into(), Value::Object(stream));
    out.insert(
        "space_counts".into(),
        json!(st
            .iter()
            .map(|x| (x.0.clone(), x.3))
            .collect::<BTreeMap<_, _>>()),
    );

    // --- 6.2 Flow -----------------------------------------------------------------------------
    let sp = rows(
        c,
        &format!(
            "SELECT COALESCE(sp.name, 'Not in a space'), r.space_id, COUNT(*) {VIS} GROUP BY 1, 2"
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, Option<String>>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
            )
        },
    );
    let (s_name, _) = argmax(
        sp.iter()
            .filter(|x| x.0 != UNSORTED)
            .map(|x| (x.0.as_str(), x.2 as f64)),
    )
    .unwrap();
    let s_id = sp.iter().find(|x| x.0 == s_name).unwrap().1.clone();
    let s_cond = s_id.map_or("r.space_id IS NULL".to_string(), |id| {
        format!("r.space_id = '{id}'")
    });
    let pr = rows(
        c,
        &format!(
            "SELECT pj.name, r.project_id, COUNT(*) {VIS} AND {s_cond} AND r.project_id IS NOT NULL
               GROUP BY 2",
        )
        .replace(
            "FROM records r",
            "FROM records r JOIN projects pj ON pj.id = r.project_id",
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, String>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
            )
        },
    );
    let (p_name, p_n) = argmax(pr.iter().map(|x| (x.0.as_str(), x.2 as f64))).unwrap();
    let p_id = &pr.iter().find(|x| x.0 == p_name).unwrap().1;
    let kd = rows(
        c,
        &format!(
            "SELECT COALESCE(r.kind, 'none'), COUNT(*) {VIS} AND {s_cond} AND r.project_id = '{p_id}' GROUP BY 1"
        ),
        |r| (r.get::<_, String>(0).unwrap(), r.get::<_, i64>(1).unwrap()),
    );
    let (k_name, _) = argmax(kd.iter().map(|x| (x.0.as_str(), x.1 as f64))).unwrap();
    out.insert(
        "flow".into(),
        json!({"space": s_name, "project": p_name, "n": p_n as i64, "kind": k_name}),
    );

    // --- 6.3 Chord ----------------------------------------------------------------------------
    let word = |s: &str| match s {
        "user" => "you",
        "assistant" => "the AI",
        "machine" => "tools",
        _ => "others",
    };
    let order = |s: &str| match s {
        "user" => 0,
        "assistant" => 1,
        "machine" => 2,
        _ => 3,
    };
    let tr = rows(
        c,
        &format!(
            "SELECT prev, speaker, COUNT(*) FROM (
               SELECT r.speaker, LAG(r.speaker) OVER (PARTITION BY r.conversation_id
                                                     ORDER BY r.created_at, r.num) AS prev
                 {VIS} AND r.conversation_id IS NOT NULL)
              WHERE prev IS NOT NULL AND prev <> speaker GROUP BY 1, 2"
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, String>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
            )
        },
    );
    let mut pairs: BTreeMap<(i32, i32), i64> = BTreeMap::new();
    for (a, b, n) in &tr {
        let (x, y) = (order(a), order(b));
        *pairs.entry((x.min(y), x.max(y))).or_default() += n;
    }
    let speakers = rows(
        c,
        &format!("SELECT r.speaker, COUNT(*) {VIS} GROUP BY 1"),
        |r| (r.get::<_, String>(0).unwrap(), r.get::<_, i64>(1).unwrap()),
    );
    let words = ["you", "the AI", "tools", "others"];
    let named: Vec<(String, f64)> = pairs
        .iter()
        .map(|((x, y), n)| {
            (
                format!("{} {}", words[*x as usize], words[*y as usize]),
                *n as f64,
            )
        })
        .collect();
    let (best, n) = argmax(named.iter().map(|(s, n)| (s.as_str(), *n))).unwrap();
    let ((bx, by), _) = pairs
        .iter()
        .find(|((x, y), _)| format!("{} {}", words[*x as usize], words[*y as usize]) == best)
        .unwrap();
    out.insert(
        "chord".into(),
        json!({"a": words[*bx as usize], "b": words[*by as usize], "n": n as i64, "groups": speakers.len()}),
    );
    out.insert(
        "speaker_counts".into(),
        json!(speakers
            .iter()
            .map(|(s, n)| (word(s).to_string(), *n))
            .collect::<BTreeMap<_, _>>()),
    );

    // --- 6.4 Clock (rings = spaces): around the hour of the day, the weekday and the month -------
    for (around, slot_sql, n_slots) in [
        ("hour", "r.hour", 24),
        ("weekday", "r.weekday - 1", 7),
        (
            "month",
            "CAST(strftime('%m', r.local_day) AS INTEGER) - 1",
            12,
        ),
    ] {
        let ch = rows(
            c,
            &format!(
                "SELECT COALESCE(sp.name, 'Not in a space'), {slot_sql}, COUNT(*) {VIS} GROUP BY 1, 2"
            ),
            |r| {
                (
                    r.get::<_, String>(0).unwrap(),
                    r.get::<_, i64>(1).unwrap(),
                    r.get::<_, i64>(2).unwrap(),
                )
            },
        );
        let mut per = vec![0i64; n_slots];
        for (_, h, n) in &ch {
            per[*h as usize] += n;
        }
        let slot = (0..n_slots).fold(0, |b, h| if per[h] > per[b] { h } else { b });
        let mut best: Option<&(String, i64, i64)> = None;
        for x in ch.iter().filter(|x| x.0 != UNSORTED) {
            best = match best {
                None => Some(x),
                Some(b)
                    if x.2 > b.2 || (x.2 == b.2 && (x.1 < b.1 || (x.1 == b.1 && x.0 < b.0))) =>
                {
                    Some(x)
                }
                b => b,
            };
        }
        let b = best.unwrap();
        let key = if around == "hour" {
            "clock".to_string()
        } else {
            format!("clock_{around}")
        };
        out.insert(
            key,
            json!({"around": around, "slot": slot, "n": per[slot], "space": b.0, "slot2": b.1, "n2": b.2}),
        );
        if around == "hour" {
            out.insert("hour_counts".into(), json!(per));
        }
    }

    // --- 6.5 Calendar -------------------------------------------------------------------------
    let days: Vec<i64> = rows(
        c,
        &format!(
            "SELECT DISTINCT CAST(julianday(r.local_day) - 2440587.5 AS INTEGER) {VIS}
                AND r.author = 'human' ORDER BY 1"
        ),
        |r| r.get(0).unwrap(),
    );
    let (mut k, mut end, mut run) = (1, days[0], 1);
    for w in days.windows(2) {
        run = if w[1] - w[0] == 1 { run + 1 } else { 1 };
        if run >= k {
            k = run;
            end = w[1];
        }
    }
    out.insert(
        "calendar".into(),
        json!({"d": days.len(), "k": k, "end": end, "first": days[0]}),
    );
    let active_days: i64 = c
        .query_row(
            &format!("SELECT COUNT(DISTINCT r.local_day) {VIS}"),
            [],
            |r| r.get(0),
        )
        .unwrap();
    out.insert("calendar_cells".into(), json!(active_days));

    // --- 6.6 Returns --------------------------------------------------------------------------
    let ment = rows(
        c,
        "SELECT e.name, COUNT(DISTINCT r.num),
                    group_concat(DISTINCT CAST(julianday(r.local_day) - 2440587.5 AS INTEGER))
               FROM entity_mentions m JOIN entities e ON e.id = m.entity_id
                    AND e.status = 'active' AND e.is_self = 0
               JOIN records r ON r.id = m.record_id
               LEFT JOIN conversations c ON c.id = r.conversation_id
              WHERE r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0
              GROUP BY e.num HAVING COUNT(DISTINCT r.num) >= 5",
        |r| {
            let ds: BTreeSet<i64> = r
                .get::<_, String>(2)
                .unwrap()
                .split(',')
                .map(|x| x.parse().unwrap())
                .collect();
            let ds: Vec<i64> = ds.into_iter().collect();
            let (k, gap) = answers::count_returns(&ds);
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, i64>(1).unwrap(),
                k,
                gap,
            )
        },
    );
    let top = ment
        .iter()
        .min_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0)))
        .unwrap();
    out.insert(
        "returns".into(),
        json!({"topic": top.0, "k": top.2, "gap": top.3, "source": "entities"}),
    );

    // --- 6.7 Lifelines ------------------------------------------------------------------------
    let life = rows(
        c,
        &format!(
            "SELECT pj.name, MIN(r.created_at), MAX(r.created_at), COUNT(*)
               {VIS} AND r.project_id IS NOT NULL GROUP BY r.project_id ORDER BY 2, 1"
        )
        .replace(
            "FROM records r",
            "FROM records r JOIN projects pj ON pj.id = r.project_id",
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, i64>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
                r.get::<_, i64>(3).unwrap(),
            )
        },
    );
    let mut longest = &life[0];
    for l in &life {
        if l.2 - l.1 > longest.2 - longest.1 {
            longest = l;
        }
    }
    let span = (longest.2 - longest.1) as f64 / DAY as f64;
    out.insert(
        "lifelines".into(),
        json!({
            "n": life.len(),
            "p": longest.0,
            "months": round(span / 30.4375),
            "days": round(span),
            "m": life.iter().filter(|l| l.2 >= now - 14 * DAY).count(),
        }),
    );
    out.insert(
        "project_counts".into(),
        json!(life
            .iter()
            .map(|l| (l.0.clone(), l.3))
            .collect::<BTreeMap<_, _>>()),
    );

    // --- 6.8 Balance --------------------------------------------------------------------------
    let bal = rows(
        c,
        &format!(
            "SELECT COALESCE(sp.name, 'Not in a space'),
                    SUM(CASE WHEN r.speaker = 'user' THEN r.token_count ELSE 0 END),
                    SUM(CASE WHEN r.speaker IN ('assistant', 'machine') THEN r.token_count ELSE 0 END),
                    SUM(r.token_count)
               {VIS} GROUP BY 1"
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, i64>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
                r.get::<_, i64>(3).unwrap(),
            )
        },
    );
    let you: i64 = bal.iter().map(|x| x.1).sum();
    let all: i64 = bal.iter().map(|x| x.3).sum();
    let (sname, ratio) = argmax(
        bal.iter()
            .filter(|x| x.0 != UNSORTED && x.1 > 0 && x.2 > 0)
            .map(|x| (x.0.as_str(), x.2 as f64 / x.1 as f64)),
    )
    .unwrap();
    out.insert(
        "balance".into(),
        json!({
            "pct": 100.0 * you as f64 / all as f64,
            "you": you,
            "total": all,
            "space": sname,
            "ratio": round(10.0 * ratio) as f64 / 10.0,
        }),
    );

    // --- 6.9 Waves ----------------------------------------------------------------------------
    let (lo, hi): (i64, i64) = c
        .query_row(
            &format!(
                "SELECT MIN(CAST(julianday(r.local_day) - 2440587.5 AS INTEGER)),
                        MAX(CAST(julianday(r.local_day) - 2440587.5 AS INTEGER)) {VIS}"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let span = (hi - lo + 1) as usize;
    let wd = rows(
        c,
        &format!(
            "SELECT COALESCE(r.kind, 'none'), CAST(julianday(r.local_day) - 2440587.5 AS INTEGER), COUNT(*)
               {VIS} GROUP BY 1, 2"
        ),
        |r| {
            (
                r.get::<_, String>(0).unwrap(),
                r.get::<_, i64>(1).unwrap(),
                r.get::<_, i64>(2).unwrap(),
            )
        },
    );
    let mut series: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (k, d, n) in &wd {
        series.entry(k.clone()).or_insert_with(|| vec![0.0; span])[(d - lo) as usize] += *n as f64;
    }
    let mut best: Option<(String, f64, usize, i64)> = None;
    let mut largest: Option<(String, f64)> = None;
    for (k, s) in &series {
        let mean = s.iter().sum::<f64>() / span as f64;
        let den: f64 = s.iter().map(|v| (v - mean) * (v - mean)).sum();
        let (mut peak, mut lag) = (f64::NEG_INFINITY, 0);
        if den > 0.0 {
            for l in 5..=120.min(span - 1) {
                let num: f64 = (0..span - l)
                    .map(|t| (s[t] - mean) * (s[t + l] - mean))
                    .sum();
                if num / den > peak {
                    peak = num / den;
                    lag = l;
                }
            }
        } else {
            peak = 0.0;
        }
        let sm = smooth(s, 2.0);
        let at = (0..span).fold(0, |b, t| if sm[t] > sm[b] { t } else { b });
        let month = month_of(lo + at as i64);
        if best
            .as_ref()
            .is_none_or(|b| peak > b.1 + 1e-12 || ((peak - b.1).abs() <= 1e-12 && *k < b.0))
        {
            best = Some((k.clone(), peak, lag, month));
        }
        let n: f64 = s.iter().sum();
        if largest
            .as_ref()
            .is_none_or(|b| n > b.1 || (n == b.1 && *k < b.0))
        {
            largest = Some((k.clone(), n));
        }
    }
    let (bk, peak, lag, month) = best.unwrap();
    out.insert(
        "waves".into(),
        if peak >= 0.3 {
            json!({"phases": 1, "kind": bk, "period": lag, "month": month, "peak": peak})
        } else {
            json!({"phases": 0, "kind": largest.unwrap().0, "peak": peak})
        },
    );
    Value::Object(out)
}

#[test]
fn every_number_of_the_first_nine_answers_comes_from_sql() {
    let dir = tempfile::tempdir().unwrap();
    let db = record(dir.path());
    let c = db.reader().unwrap();
    let last: i64 = c
        .query_row(&format!("SELECT MAX(r.created_at) {VIS}"), [], |r| r.get(0))
        .unwrap();
    // "now" three days after the last entry's day began: the 30-day windows cut through the data
    let now = (last / DAY) * DAY + 12 * 3_600_000 - 3 * DAY;
    let reference = reference(&c, now);
    // the status line's count is the views' count: hidden and "Not mine" entries are left out of both
    let visible: i64 = c
        .query_row(&format!("SELECT COUNT(*) {VIS}"), [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        cortex_core::search::counts(&c).unwrap()["records"],
        json!(visible)
    );
    let fx = fixture_dir();
    if std::env::var("CORTEX_WRITE_ANSWERS_FIXTURE").is_ok_and(|v| v == "1") {
        use base64::Engine as _;
        std::fs::create_dir_all(&fx).unwrap();
        let snap = viz::snapshot(&c).unwrap();
        let meta = serde_json::to_vec(&snap.meta).unwrap();
        let mut bin = Vec::new();
        bin.extend_from_slice(&u32::try_from(meta.len()).unwrap().to_le_bytes());
        bin.extend_from_slice(&meta);
        bin.extend_from_slice(&snap.bytes);
        let b64 = base64::engine::general_purpose::STANDARD;
        let data = json!({
            "snapshot": b64.encode(&bin),
            "days": b64.encode(answers::local_days(&c).unwrap()),
            "returns": answers::returns(&c).unwrap(),
        });
        std::fs::write(
            fx.join("data.json"),
            serde_json::to_string(&data).unwrap() + "\n",
        )
        .unwrap();
        std::fs::write(
            fx.join("ref.json"),
            serde_json::to_string_pretty(&reference).unwrap() + "\n",
        )
        .unwrap();
    }
    let committed: Value =
        serde_json::from_str(&std::fs::read_to_string(fx.join("ref.json")).unwrap()).unwrap();
    assert_eq!(
        committed, reference,
        "app/src/canvas/answers/fixture/ref.json is not what SQL says (CORTEX_WRITE_ANSWERS_FIXTURE=1)"
    );
    // the snapshot beside it is of the same record: same number of entries
    use base64::Engine as _;
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string(fx.join("data.json")).unwrap()).unwrap();
    let snap = base64::engine::general_purpose::STANDARD
        .decode(data["snapshot"].as_str().unwrap())
        .unwrap();
    let len = u32::from_le_bytes(snap[0..4].try_into().unwrap()) as usize;
    let meta: Value = serde_json::from_slice(&snap[4..4 + len]).unwrap();
    let visible: i64 = c
        .query_row(&format!("SELECT COUNT(*) {VIS}"), [], |r| r.get(0))
        .unwrap();
    assert_eq!(meta["records"], json!(visible));
}

#[test]
fn local_days_cover_every_visible_entry_and_returns_rank_by_returns() {
    let dir = tempfile::tempdir().unwrap();
    let db = record(dir.path());
    let c = db.reader().unwrap();
    let bin = answers::local_days(&c).unwrap();
    assert_eq!(&bin[0..4], answers::DAYS_MAGIC);
    let n = u32::from_le_bytes(bin[4..8].try_into().unwrap()) as usize;
    let visible: i64 = c
        .query_row(&format!("SELECT COUNT(*) {VIS}"), [], |r| r.get(0))
        .unwrap();
    assert_eq!(n as i64, visible);
    assert_eq!(bin.len(), 8 + 8 * n);
    // the hidden entry (num 5) is not in the column
    let nums: Vec<u32> = (0..n)
        .map(|k| u32::from_le_bytes(bin[8 + k * 8..12 + k * 8].try_into().unwrap()))
        .collect();
    assert!(!nums.contains(&5));
    assert!(nums.windows(2).all(|w| w[0] < w[1]));
    let first_day = i32::from_le_bytes(bin[12..16].try_into().unwrap());
    let want: String = c
        .query_row(
            "SELECT local_day FROM records WHERE num = ?1",
            params![nums[0]],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        i64::from(first_day),
        answers::day_number(&c, &want).unwrap()
    );
    let r = answers::returns(&c).unwrap();
    assert_eq!(r["source"], "entities");
    let topics = r["topics"].as_array().unwrap();
    assert!(!topics.is_empty() && topics.len() <= answers::TOP_TOPICS);
    // the never-mentioned word is not a topic; every topic has at least five entries
    assert!(topics.iter().all(|t| t["name"] != "zzz-never"));
    assert!(topics
        .iter()
        .all(|t| t["nums"].as_array().unwrap().len() >= answers::MIN_MENTIONS));
}

/// Development only: the same spaces, kinds and entities in a development service's record
/// (`CORTEX_ANSWERS_ENRICH=<home>` with its `dev.key`, `CORTEX_DEMO_CORPUS` = the corpus it imported),
/// so the views can be looked at on the whole demo corpus. Run with the service stopped. Spaces the
/// record has already (`seed_views` for Directions and Strata) are reused by their slug; entities only
/// once.
#[test]
#[ignore = "development tool, needs a record folder"]
fn enrich_a_development_record() {
    let home = PathBuf::from(std::env::var("CORTEX_ANSWERS_ENRICH").unwrap());
    let h = cortex_core::paths::Home::resolve(Some(&home)).unwrap();
    let mk = cortex_core::keys::master_key(&h, &cortex_core::keys::KeySource::File).unwrap();
    let key = cortex_core::keys::db_key(&mk, cortex_core::keys::DB_EPOCH);
    let db = Db::open(&home.join("cortex.db"), &key).unwrap();
    let corpus = std::fs::read(std::env::var("CORTEX_DEMO_CORPUS").unwrap()).unwrap();
    let w = db.writer();
    let have: i64 = w
        .query_row(
            "SELECT COUNT(*) FROM entities WHERE created_by = 'test'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(have, 0, "this record was enriched already");
    enrich(&w, &corpus);
}
