//! The table builder's numbers against SQL reference queries (phase-5 acceptance: "every view answers
//! its question with correct numbers, checked against SQL reference queries").
//!
//! The reference counts every cell on its own with a query written independently of the builder:
//! one `COUNT(*)` over the visible records with a condition per property (`LIKE` for months,
//! `BETWEEN` for weeks, `EXISTS` for tags and folders, …). Every pair of properties is checked on an
//! invented record that has entries in several months, hours, sources, spaces, projects, folders and
//! tags, plus a hidden entry and a conversation marked "Not mine" that must never be counted. The same
//! check runs on the demo corpus when it is there (`demo/out/corpus.ndjson` or `CORTEX_DEMO_CORPUS`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names,
    reason = "tests"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ids::new_id;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::record;
use cortex_core::tables::{self, Axis, Config, Dim, Filter, Merge, Order, Table};
use rusqlite::{params, Connection};

/// Thursday 3 December 2026, 09:00 UTC.
const T0: i64 = 1_796_288_400_000;
const DAY: i64 = 86_400_000;

struct World {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[7u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    World {
        _dir: dir,
        db,
        clock,
    }
}

impl World {
    /// Store a conversation of `kind` whose messages were written at the given times.
    fn add(&self, kind: &str, ext: &str, msgs: &[(&str, i64)]) -> (String, Vec<String>) {
        let messages: Vec<NormMessage> = msgs
            .iter()
            .enumerate()
            .map(|(i, (speaker, at))| NormMessage {
                external_id: format!("{ext}-m{i}"),
                speaker: (*speaker).to_string(),
                author: if *speaker == "user" {
                    "human"
                } else {
                    "machine"
                }
                .to_string(),
                claimed_at_ms: Some(*at),
                text: format!("message {i} of {ext} said by {speaker}"),
                ..NormMessage::default()
            })
            .collect();
        let conv = NormConversation {
            external_id: ext.to_string(),
            title: Some(format!("Conversation {ext}")),
            ..NormConversation::default()
        };
        let mut w = self.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let src = record::ensure_source(&tx, kind, kind, Some(kind), self.clock.now_ms()).unwrap();
        let st = ingest::store_batch(
            &tx,
            &ledger,
            &src,
            kind,
            kind,
            &conv,
            &messages,
            Capture::Import,
        )
        .unwrap();
        assert_eq!(st.ids.len(), msgs.len());
        let id: String = tx
            .query_row(
                "SELECT id FROM conversations WHERE external_id = ?1",
                [ext],
                |r| r.get(0),
            )
            .unwrap();
        tx.commit().unwrap();
        (id, st.ids)
    }
}

fn insert_space(c: &Connection, name: &str) -> String {
    let id = new_id("spc");
    c.execute(
        "INSERT INTO spaces(id, name, slug, color, created_by, created_at)
         VALUES (?1, ?2, lower(?2), '#7C5CFF', 'user', 0)",
        params![id, name],
    )
    .unwrap();
    id
}

fn insert_project(c: &Connection, name: &str) -> String {
    let id = new_id("prj");
    c.execute(
        "INSERT INTO projects(id, name, slug, created_by, created_at)
         VALUES (?1, ?2, lower(?2), 'user', 0)",
        params![id, name],
    )
    .unwrap();
    id
}

fn insert_folder(c: &Connection, name: &str) -> String {
    let id = new_id("fld");
    c.execute(
        "INSERT INTO folders(id, name, origin, created_by, created_at, updated_at)
         VALUES (?1, ?2, 'user', 'user', 0, 0)",
        params![id, name],
    )
    .unwrap();
    id
}

fn insert_tag(c: &Connection, name: &str) -> String {
    let id = new_id("tag");
    c.execute(
        "INSERT INTO tags(id, name, created_by, created_at) VALUES (?1, ?2, 'user', 0)",
        params![id, name],
    )
    .unwrap();
    id
}

/// An invented record with something in every property.
fn varied() -> World {
    let w = world();
    let mut ids = Vec::new();
    // four conversations over half a year, at different hours and from two sources
    let plan: [(&str, &str, i64, usize); 6] = [
        ("claude_code", "a", T0 - 170 * DAY, 9),
        ("claude_code", "b", T0 - 120 * DAY + 5 * 3_600_000, 7),
        ("chatgpt_export", "c", T0 - 75 * DAY + 13 * 3_600_000, 11),
        ("chatgpt_export", "d", T0 - 30 * DAY + 2 * 3_600_000, 6),
        ("claude_code", "e", T0 - 3 * DAY + 8 * 3_600_000, 8),
        ("claude_code", "f", T0 - 10 * DAY, 4), // "Not mine"
    ];
    let mut not_mine = String::new();
    for (kind, ext, start, n) in plan {
        let msgs: Vec<(&str, i64)> = (0..n)
            .map(|i| {
                let speaker = match i % 4 {
                    0 | 2 => "user",
                    1 => "assistant",
                    _ => "machine",
                };
                // spread over days and hours: 0, 1 day 3 h, 2 days 6 h, …
                (speaker, start + i as i64 * (DAY + 3 * 3_600_000))
            })
            .collect();
        let (conv, r) = w.add(kind, ext, &msgs);
        if ext == "f" {
            not_mine = conv;
        }
        ids.extend(r);
    }
    let c = w.db.writer();
    c.execute(
        "UPDATE conversations SET not_mine = 1, not_mine_at = 1 WHERE id = ?1",
        [&not_mine],
    )
    .unwrap();
    let spaces = [
        insert_space(&c, "Writing"),
        insert_space(&c, "Building"),
        insert_space(&c, "Home"),
    ];
    let projects = [insert_project(&c, "Atlas"), insert_project(&c, "Tidepool")];
    let folders = [insert_folder(&c, "Drafts"), insert_folder(&c, "Ideas")];
    let tags = [
        insert_tag(&c, "urgent"),
        insert_tag(&c, "later"),
        insert_tag(&c, "money"),
    ];
    let kinds = ["question", "answer", "idea", "code", "decision"];
    for (i, id) in ids.iter().enumerate() {
        if i % 5 != 4 {
            c.execute(
                "UPDATE records SET space_id = ?2 WHERE id = ?1",
                params![id, spaces[i % 3]],
            )
            .unwrap();
        }
        if i % 3 != 0 {
            c.execute(
                "UPDATE records SET project_id = ?2 WHERE id = ?1",
                params![id, projects[i % 2]],
            )
            .unwrap();
        }
        if i % 4 != 3 {
            c.execute(
                "UPDATE records SET kind = ?2 WHERE id = ?1",
                params![id, kinds[i % 5]],
            )
            .unwrap();
        }
        if i % 2 == 0 {
            c.execute(
                "INSERT INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at)
                 VALUES (?1, 'record', ?2, 1, 'user', 0)",
                params![folders[(i / 2) % 2], id],
            )
            .unwrap();
        }
        // tags: some none, some one, some two (an entry with two tags counts under both)
        for (k, t) in tags.iter().enumerate() {
            if (i + k) % 3 == 0 || (k == 2 && i % 7 == 0) {
                c.execute(
                    "INSERT OR IGNORE INTO taggings(tag_id, object_type, object_id, created_by, created_at)
                     VALUES (?1, 'record', ?2, 'user', 0)",
                    params![t, id],
                )
                .unwrap();
            }
        }
    }
    // one entry hidden by the person: never counted
    c.execute(
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE id = ?1",
        [&ids[3]],
    )
    .unwrap();
    drop(c);
    w
}

// ------------------------------------------------------------------------------------------------
// the reference
// ------------------------------------------------------------------------------------------------

const VISIBLE: &str = "r.is_current = 1 AND r.hidden = 0 AND NOT EXISTS
    (SELECT 1 FROM conversations c WHERE c.id = r.conversation_id AND c.not_mine = 1)";

/// "The entry has this value", written without the builder's expressions.
fn pred(dim: Dim, key: &str) -> (String, Vec<String>) {
    let k = key.to_string();
    let none = key.is_empty();
    match dim {
        Dim::Month | Dim::Year => ("r.local_day LIKE ? || '-%'".into(), vec![k]),
        Dim::Week => {
            // the key is the Monday of the week
            let d: jiff::civil::Date = key.parse().unwrap();
            assert_eq!(d.weekday(), jiff::civil::Weekday::Monday, "{key}");
            let end = d.checked_add(jiff::Span::new().days(6)).unwrap().to_string();
            ("r.local_day BETWEEN ? AND ?".into(), vec![k, end])
        }
        Dim::Day => ("r.local_day = ?".into(), vec![k]),
        Dim::Weekday => ("r.weekday = CAST(? AS INTEGER)".into(), vec![k]),
        Dim::Hour => ("r.hour = CAST(? AS INTEGER)".into(), vec![k]),
        Dim::Space if none => ("r.space_id IS NULL".into(), vec![]),
        Dim::Space => ("r.space_id = ?".into(), vec![k]),
        Dim::Project if none => ("r.project_id IS NULL".into(), vec![]),
        Dim::Project => ("r.project_id = ?".into(), vec![k]),
        Dim::Kind if none => ("r.kind IS NULL".into(), vec![]),
        Dim::Kind => ("r.kind = ?".into(), vec![k]),
        Dim::Folder if none => (
            "NOT EXISTS (SELECT 1 FROM folder_membership m WHERE m.object_type = 'record'
               AND m.object_id = r.id AND m.is_primary = 1)"
                .into(),
            vec![],
        ),
        Dim::Folder => (
            "EXISTS (SELECT 1 FROM folder_membership m WHERE m.object_type = 'record'
               AND m.object_id = r.id AND m.is_primary = 1 AND m.folder_id = ?)"
                .into(),
            vec![k],
        ),
        Dim::Tag if none => (
            "NOT EXISTS (SELECT 1 FROM taggings t WHERE t.object_type = 'record' AND t.object_id = r.id)"
                .into(),
            vec![],
        ),
        Dim::Tag => (
            "EXISTS (SELECT 1 FROM taggings t WHERE t.object_type = 'record' AND t.object_id = r.id
               AND t.tag_id = ?)"
                .into(),
            vec![k],
        ),
        Dim::Source => (
            "(SELECT s.kind FROM sources s WHERE s.id = r.source_id) = ?".into(),
            vec![k],
        ),
        Dim::Speaker => ("r.speaker = ?".into(), vec![k]),
        Dim::Author => ("r.author = ?".into(), vec![k]),
    }
}

fn reference(c: &Connection, conds: &[(String, Vec<String>)]) -> i64 {
    let mut sql = format!("SELECT COUNT(*) FROM records r WHERE {VISIBLE}");
    let mut ps = Vec::new();
    for (s, p) in conds {
        sql.push_str(" AND (");
        sql.push_str(s);
        sql.push(')');
        ps.extend(p.iter().cloned());
    }
    c.query_row(&sql, rusqlite::params_from_iter(ps.iter()), |r| r.get(0))
        .unwrap()
}

fn visible(c: &Connection) -> i64 {
    reference(c, &[])
}

/// Check every cell of `t` against the reference (plain keys only: no merge, no "Other").
fn check_cells(c: &Connection, cfg: &Config, t: &Table) {
    let extra: Vec<(String, Vec<String>)> = cfg
        .filter
        .iter()
        .map(|f| {
            let parts: Vec<(String, Vec<String>)> = f.keys.iter().map(|k| pred(f.dim, k)).collect();
            let sql = parts
                .iter()
                .map(|(s, _)| format!("({s})"))
                .collect::<Vec<_>>()
                .join(" OR ");
            (sql, parts.into_iter().flat_map(|(_, p)| p).collect())
        })
        .collect();
    for (i, d) in t.down.values.iter().enumerate() {
        for (j, a) in t.across.values.iter().enumerate() {
            let mut conds = extra.clone();
            conds.push(pred(cfg.across.dim, &a.key));
            if let Some(dd) = &cfg.down {
                conds.push(pred(dd.dim, &d.key));
            }
            let want = reference(c, &conds);
            assert_eq!(
                t.cells[i][j],
                want,
                "{:?} × {:?}: {} / {}",
                cfg.down.as_ref().map(|x| x.dim),
                cfg.across.dim,
                d.label,
                a.label
            );
        }
    }
    // every value with entries is shown (nothing folded or hidden here), and the totals add up
    let want_entries = reference(c, &extra);
    assert_eq!(t.entries, want_entries);
    let sum: i64 = t.cells.iter().flatten().sum();
    assert_eq!(sum, t.total);
    for (i, d) in t.down.values.iter().enumerate() {
        assert_eq!(d.count, t.cells[i].iter().sum::<i64>(), "row {}", d.label);
    }
    for (j, a) in t.across.values.iter().enumerate() {
        assert_eq!(
            a.count,
            t.cells.iter().map(|r| r[j]).sum::<i64>(),
            "column {}",
            a.label
        );
    }
    let multi = |d: Dim| matches!(d, Dim::Tag | Dim::Folder);
    if !multi(cfg.across.dim) && !cfg.down.as_ref().is_some_and(|d| multi(d.dim)) {
        // single-valued on both axes: every entry is in exactly one cell
        assert_eq!(t.total, want_entries);
    }
    // the answer says the total and the largest cell
    if t.total > 0 {
        assert!(t.answer.contains(&tables::grouped(t.total)), "{}", t.answer);
        assert!(t.answer.contains(&tables::grouped(t.max)), "{}", t.answer);
    }
}

fn cfg(a: Dim, d: Option<Dim>) -> Config {
    Config {
        across: Axis::of(a),
        down: d.map(Axis::of),
        filter: None,
        from: None,
        to: None,
    }
}

#[test]
fn every_pair_of_properties_matches_the_reference() {
    let w = varied();
    let c = w.db.reader().unwrap();
    let n = visible(&c);
    assert!(n > 30, "{n}");
    let mut checked = 0;
    for a in Dim::ALL {
        let t = tables::compute(&c, &cfg(a, None)).unwrap();
        check_cells(&c, &cfg(a, None), &t);
        assert_eq!(t.down.values[0].label, "All entries");
        for d in Dim::ALL {
            if a == d {
                continue;
            }
            let k = cfg(a, Some(d));
            let t = tables::compute(&c, &k).unwrap();
            check_cells(&c, &k, &t);
            checked += t.cells.iter().flatten().count();
        }
    }
    assert!(checked > 2000, "{checked} cells");
}

#[test]
fn hidden_and_not_mine_never_count() {
    let w = varied();
    let c = w.db.reader().unwrap();
    let all: i64 = c
        .query_row("SELECT COUNT(*) FROM records", [], |r| r.get(0))
        .unwrap();
    let t = tables::compute(&c, &cfg(Dim::Speaker, None)).unwrap();
    // 45 records stored, 4 in the "Not mine" conversation, 1 hidden
    assert_eq!(all, 45);
    assert_eq!(t.total, 40);
}

#[test]
fn labels_order_and_sentence() {
    let w = varied();
    let c = w.db.reader().unwrap();
    let t = tables::compute(&c, &cfg(Dim::Month, Some(Dim::Space))).unwrap();
    // months in date order, labelled "Jun 2026"
    let keys: Vec<&str> = t.across.values.iter().map(|v| v.key.as_str()).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);
    assert!(
        t.across.values.iter().any(|v| v.label == "Dec 2026"),
        "{:?}",
        t.across.values
    );
    // spaces by count, largest first; the unsorted ones say so
    let counts: Vec<i64> = t.down.values.iter().map(|v| v.count).collect();
    assert!(counts.windows(2).all(|p| p[0] >= p[1]), "{counts:?}");
    assert!(t.down.values.iter().any(|v| v.label == "Not in a space"));
    assert_eq!(t.question, "How many entries by space and month?");
    assert!(t.answer.starts_with("40 in all over "), "{}", t.answer);
    // by name
    let mut k = cfg(Dim::Space, None);
    k.across.order = Some(Order::Name);
    let t = tables::compute(&c, &k).unwrap();
    let labels: Vec<&str> = t.across.values.iter().map(|v| v.label.as_str()).collect();
    assert_eq!(labels, ["Building", "Home", "Not in a space", "Writing"]);
    // weekdays and hours have words
    let t = tables::compute(&c, &cfg(Dim::Weekday, Some(Dim::Hour))).unwrap();
    assert!(t.across.values.iter().all(|v| v.label.ends_with("day")));
    assert!(t.down.values.iter().all(|v| v.label.ends_with(":00")));
    let t = tables::compute(&c, &cfg(Dim::Speaker, Some(Dim::Source))).unwrap();
    assert!(t.across.values.iter().any(|v| v.label == "You"));
    assert!(t.down.values.iter().any(|v| v.label == "Claude Code"));
}

fn key_of(t: &[tables::Value1], label: &str) -> String {
    t.iter().find(|v| v.label == label).unwrap().key.clone()
}

#[test]
fn merge_largest_hide_and_filter_are_exact() {
    let w = varied();
    let c = w.db.reader().unwrap();
    let base = tables::compute(&c, &cfg(Dim::Space, Some(Dim::Speaker))).unwrap();
    let writing = key_of(&base.across.values, "Writing");
    let home = key_of(&base.across.values, "Home");

    // merge two spaces: one value, counted as the reference counts "either of them"
    let mut k = cfg(Dim::Space, Some(Dim::Speaker));
    k.across.merge = vec![Merge {
        keys: vec![writing.clone(), home.clone()],
        label: None,
    }];
    let t = tables::compute(&c, &k).unwrap();
    let m = t.across.values.iter().find(|v| v.key == "~m0").unwrap();
    assert_eq!(m.label, "Writing + Home");
    let either = format!(
        "({}) OR ({})",
        pred(Dim::Space, &writing).0,
        pred(Dim::Space, &home).0
    );
    assert_eq!(
        m.count,
        reference(&c, &[(either.clone(), vec![writing.clone(), home.clone()])])
    );
    assert_eq!(t.across.values.len(), base.across.values.len() - 1);
    for (i, d) in t.down.values.iter().enumerate() {
        let j = t.across.values.iter().position(|v| v.key == "~m0").unwrap();
        let want = reference(
            &c,
            &[
                (either.clone(), vec![writing.clone(), home.clone()]),
                pred(Dim::Speaker, &d.key),
            ],
        );
        assert_eq!(t.cells[i][j], want, "{}", d.label);
    }

    // tags: an entry with both merged tags counts once in the merged value
    let tb = tables::compute(&c, &cfg(Dim::Tag, None)).unwrap();
    let urgent = key_of(&tb.across.values, "urgent");
    let later = key_of(&tb.across.values, "money");
    let mut k = cfg(Dim::Tag, Some(Dim::Month));
    k.across.merge = vec![Merge {
        keys: vec![urgent.clone(), later.clone()],
        label: Some("Soon".into()),
    }];
    let t = tables::compute(&c, &k).unwrap();
    let m = t.across.values.iter().find(|v| v.label == "Soon").unwrap();
    let either = format!(
        "({}) OR ({})",
        pred(Dim::Tag, &urgent).0,
        pred(Dim::Tag, &later).0
    );
    let want = reference(&c, &[(either, vec![urgent.clone(), later.clone()])]);
    assert_eq!(m.count, want);
    let separate = tb
        .across
        .values
        .iter()
        .find(|v| v.key == urgent)
        .unwrap()
        .count
        + tb.across
            .values
            .iter()
            .find(|v| v.key == later)
            .unwrap()
            .count;
    assert!(
        want < separate,
        "some entries carry both tags: {want} < {separate}"
    );

    // largest 2: the two biggest projects-or-none, the rest as "Other", nothing lost
    let mut k = cfg(Dim::Kind, Some(Dim::Space));
    k.across.largest = 2;
    let t = tables::compute(&c, &k).unwrap();
    assert_eq!(t.across.values.len(), 3);
    assert_eq!(t.across.values[2].label, "Other");
    let full = tables::compute(&c, &cfg(Dim::Kind, None)).unwrap();
    assert_eq!(t.across.values[0].count, full.across.values[0].count);
    assert_eq!(t.across.values[1].count, full.across.values[1].count);
    let rest: i64 = full.across.values[2..].iter().map(|v| v.count).sum();
    assert_eq!(t.across.values[2].count, rest);
    assert_eq!(t.total, visible(&c));
    // the same on a multi-valued property: "Other" counts each entry once
    let mut k = cfg(Dim::Tag, None);
    k.across.largest = 1;
    let t = tables::compute(&c, &k).unwrap();
    let top = &t.across.values[0];
    let others: Vec<&tables::Value1> = tb
        .across
        .values
        .iter()
        .filter(|v| v.key != top.key)
        .collect();
    let mut sql = Vec::new();
    let mut ps = Vec::new();
    for o in &others {
        let (s, p) = pred(Dim::Tag, &o.key);
        sql.push(format!("({s})"));
        ps.extend(p);
    }
    assert_eq!(t.across.values[1].label, "Other");
    assert_eq!(
        t.across.values[1].count,
        reference(&c, &[(sql.join(" OR "), ps)])
    );

    // hide: a hidden value leaves the table and the totals, and is listed as hidden
    let mut k = cfg(Dim::Space, Some(Dim::Speaker));
    k.across.hide = vec![writing.clone()];
    let t = tables::compute(&c, &k).unwrap();
    assert!(t.across.values.iter().all(|v| v.key != writing));
    assert_eq!(t.across.hidden.len(), 1);
    assert_eq!(
        t.total,
        visible(&c)
            - base
                .across
                .values
                .iter()
                .find(|v| v.key == writing)
                .unwrap()
                .count
    );

    // filter (the third property) and days
    let mut k = cfg(Dim::Month, Some(Dim::Speaker));
    k.filter = Some(Filter {
        dim: Dim::Space,
        keys: vec![home.clone(), String::new()],
    });
    let t = tables::compute(&c, &k).unwrap();
    check_cells(&c, &k, &t);
    let mut k = cfg(Dim::Source, Some(Dim::Kind));
    k.filter = Some(Filter {
        dim: Dim::Tag,
        keys: vec![urgent.clone(), String::new()],
    });
    let t = tables::compute(&c, &k).unwrap();
    check_cells(&c, &k, &t);
    let mut k = cfg(Dim::Day, None);
    let first = base_day(&c, "MIN");
    k.from = Some(first.clone());
    k.to = Some(first.clone());
    let t = tables::compute(&c, &k).unwrap();
    assert_eq!(t.across.values.len(), 1);
    assert_eq!(t.total, reference(&c, &[pred(Dim::Day, &first)]));
    k.from = Some("2026-13-x".into());
    assert!(tables::compute(&c, &k).is_err());
}

fn base_day(c: &Connection, f: &str) -> String {
    c.query_row(
        &format!("SELECT {f}(r.local_day) FROM records r WHERE {VISIBLE}"),
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn saved_tables_keep_what_was_saved() {
    let w = world();
    let c = w.db.writer();
    let cfg = serde_json::json!({"kind": "table", "form": "waves", "scale": "log",
        "table": {"across": {"dim": "week"}, "down": {"dim": "tag", "largest": 5}}});
    let s = tables::create(&c, "Tags by week", &cfg, 10).unwrap();
    let u = tables::update(&c, &s.id, Some("Tag waves"), None, 20).unwrap();
    assert_eq!(u.view_config, cfg);
    assert_eq!((u.created_at, u.updated_at), (10, 20));
    let d = tables::duplicate(&c, &s.id, 30).unwrap();
    assert_eq!(d.name, "Tag waves copy");
    let list = tables::list(&c).unwrap();
    assert_eq!(list[0].id, d.id, "the last changed first");
    let view = serde_json::json!({"kind": "view", "form": "wheel", "spec": {"largest": 10}});
    let v = tables::create(&c, "Wheel", &view, 40).unwrap();
    assert_eq!(tables::get(&c, &v.id).unwrap().view_config, view);
    assert!(tables::delete(&c, &v.id).unwrap());
    assert!(!tables::delete(&c, &v.id).unwrap());
    assert!(tables::update(&c, &s.id, Some(" "), None, 50).is_err());
}

/// The same reference on the demo corpus (a few thousand entries over nine months), if present.
#[test]
fn demo_corpus_matches_the_reference() {
    let path = std::env::var_os("CORTEX_DEMO_CORPUS").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/out/corpus.ndjson"),
        std::path::PathBuf::from,
    );
    if !path.exists() {
        eprintln!("demo corpus not found, skipped: {}", path.display());
        return;
    }
    let w = world();
    cortex_core::ingest::demo::install(&w.db, &w.clock, &path, 4000).unwrap();
    let c = w.db.reader().unwrap();
    for (a, d) in [
        (Dim::Month, Some(Dim::Project)),
        (Dim::Month, Some(Dim::Space)),
        (Dim::Week, Some(Dim::Speaker)),
        (Dim::Weekday, Some(Dim::Hour)),
        (Dim::Source, Some(Dim::Kind)),
        (Dim::Day, None),
    ] {
        let k = cfg(a, d);
        let t = tables::compute(&c, &k).unwrap();
        assert!(t.total > 1000, "{a:?}: {}", t.total);
        check_cells(&c, &k, &t);
    }
}

#[test]
fn time_axes_have_no_gaps() {
    let w = varied();
    let c = w.db.reader().unwrap();
    for dim in [Dim::Day, Dim::Week, Dim::Month, Dim::Hour] {
        let k = cfg(dim, Some(Dim::Speaker));
        let t = tables::compute(&c, &k).unwrap();
        check_cells(&c, &k, &t);
        let keys: Vec<&str> = t.across.values.iter().map(|v| v.key.as_str()).collect();
        // consecutive values from the first to the last entry, the empty ones counted 0
        let first = keys[0];
        let last = keys[keys.len() - 1];
        let n = match dim {
            Dim::Hour => last.parse::<usize>().unwrap() - first.parse::<usize>().unwrap() + 1,
            Dim::Month => {
                let m = |k: &str| {
                    k[..4].parse::<usize>().unwrap() * 12 + k[5..7].parse::<usize>().unwrap()
                };
                m(last) - m(first) + 1
            }
            _ => {
                let d0: jiff::civil::Date = first.parse().unwrap();
                let d1: jiff::civil::Date = last.parse().unwrap();
                let days = usize::try_from((d1 - d0).get_days()).unwrap();
                if dim == Dim::Week {
                    days / 7 + 1
                } else {
                    days + 1
                }
            }
        };
        assert_eq!(keys.len(), n, "{dim:?}");
        assert!(
            t.across.values.iter().any(|v| v.count == 0),
            "{dim:?} has empty values"
        );
    }
}
