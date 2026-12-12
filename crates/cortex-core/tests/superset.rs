//! Spec 02 "Tests & Abnahme" 1–4 and 6–19 on a temporary record (Canvas board §3, Collections & types
//! §4, Outliner §5), plus the migration from the record of the last phase. Test 5 (5,000 cards at
//! 60 fps) is a frame-time measurement in the browser (`scripts/superset_demo.mjs perf`); test 16's
//! "2 s without a change" is the app's timer (`app/src/outline/model.test.ts`), its "exactly one
//! entry" is here. All names and texts are invented.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::similar_names,
    clippy::many_single_char_names,
    reason = "tests"
)]

use cortex_core::canvas::{self, fill, format, By, NewCard};
use cortex_core::clock::{Clock, SystemClock};
use cortex_core::collections::{query, types, values, vault as cvault};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::outline;
use cortex_core::superset::ObjectRef;
use cortex_core::Record;
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const DAY: i64 = 86_400_000;

fn base() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/superset-tests");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::canonicalize(p).unwrap()
}

struct Env {
    _dir: tempfile::TempDir,
    rec: Record,
    vault: PathBuf,
}

fn env() -> Env {
    let dir = tempfile::Builder::new()
        .prefix("s")
        .tempdir_in(base())
        .unwrap();
    let rec = Record::open(
        Some(&dir.path().join("rec")),
        &KeySource::File,
        &SystemClock,
    )
    .unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    Env {
        _dir: dir,
        rec,
        vault,
    }
}

fn ledger_count(c: &Connection) -> i64 {
    c.query_row("SELECT count(*) FROM ledger_entries", [], |r| r.get(0))
        .unwrap()
}

/// A note of the person (sealed `add`), with its file in the vault.
fn note(e: &Env, title: &str, body: &str) -> String {
    let mut w = e.rec.db.writer();
    let tx = w
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let v = cortex_core::alive::write::create(&tx, &l, title, body, SystemClock.now_ms()).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    cortex_core::alive::write::write_file(&tx, &e.vault, &id).unwrap();
    tx.commit().unwrap();
    id
}

fn entry(e: &Env, ext: &str, text: &str, claimed: Option<i64>) -> String {
    let mut w = e.rec.db.writer();
    let tx = w
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &tx,
        "quick_capture",
        "Quick capture",
        None,
        SystemClock.now_ms(),
    )
    .unwrap();
    let st = store_batch(
        &tx,
        &l,
        &src,
        "quick_capture",
        "capture",
        &NormConversation {
            external_id: format!("c-{ext}"),
            ..NormConversation::default()
        },
        &[NormMessage {
            external_id: ext.into(),
            speaker: "user".into(),
            author: "human".into(),
            text: text.into(),
            claimed_at_ms: claimed,
            ..NormMessage::default()
        }],
        if claimed.is_some() {
            Capture::Import
        } else {
            Capture::Live
        },
    )
    .unwrap();
    tx.commit().unwrap();
    st.ids[0].clone()
}

fn with_tx<T>(e: &Env, f: impl FnOnce(&Connection, &Ledger<'_>) -> T) -> T {
    let mut w = e.rec.db.writer();
    let tx = w
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let out = f(&tx, &l);
    tx.commit().unwrap();
    out
}

fn board(e: &Env, name: &str) -> String {
    canvas::create(
        &e.rec.db.writer(),
        &e.vault,
        name,
        "user",
        SystemClock.now_ms(),
    )
    .unwrap()
    .id
}

fn file_of(e: &Env, id: &str) -> PathBuf {
    // a reader: tests call this while they hold the writer
    let rel = canvas::info(&e.rec.db.reader().unwrap(), id).unwrap().file;
    e.vault.join(rel)
}

/// A JSON Canvas 1.0 reader written from the format's description only, as another program reads
/// it: what it needs must be there, everything else is ignored.
fn foreign_reader_accepts(text: &str) -> Result<usize, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let nodes = v.get("nodes").and_then(Value::as_array).ok_or("no nodes")?;
    let edges = v.get("edges").and_then(Value::as_array).ok_or("no edges")?;
    let mut ids = std::collections::HashSet::new();
    for n in nodes {
        let id = n["id"].as_str().ok_or("node without id")?;
        if !ids.insert(id) {
            return Err(format!("duplicate {id}"));
        }
        for k in ["x", "y", "width", "height"] {
            if !n[k].is_i64() {
                return Err(format!("{id}.{k} is not an integer"));
            }
        }
        match n["type"].as_str() {
            Some("text") if n["text"].is_string() => {}
            Some("file") if n["file"].is_string() => {}
            Some("link") if n["url"].is_string() => {}
            Some("group") => {}
            t => return Err(format!("{id}: bad type {t:?}")),
        }
    }
    for e in edges {
        for k in ["fromNode", "toNode"] {
            let to = e[k].as_str().ok_or("edge end missing")?;
            if !ids.contains(to) {
                return Err(format!("edge to unknown {to}"));
            }
        }
    }
    Ok(nodes.len())
}

#[test]
fn t01_board_file_with_cortex_data_is_a_valid_json_canvas() {
    let e = env();
    let n = note(&e, "Pricing", "Annual plan or monthly?");
    let b = board(&e, "Pricing board");
    let keys = with_tx(&e, |tx, l| {
        canvas::add_cards(
            tx,
            l,
            &e.vault,
            &b,
            &[
                NewCard::Object(ObjectRef::new("note", &n).unwrap()),
                NewCard::Text("Open question: annual plan?".into()),
                NewCard::Link("https://example.org/article".into()),
            ],
            None,
            Some("Phase 1"),
            By::Person,
        )
        .unwrap()
    });
    let c = e.rec.db.writer();
    canvas::add_arrow(
        &c,
        &e.vault,
        &b,
        &keys[1],
        &keys[0],
        Some("left"),
        Some("right"),
        By::Person,
        1,
    )
    .unwrap();
    let text = std::fs::read_to_string(file_of(&e, &b)).unwrap();
    assert_eq!(foreign_reader_accepts(&text), Ok(4), "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert!(v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["cortex"]["record_id"].is_string()));
    assert!(v["edges"][0]["cortex"]["link_id"].is_string());
    // a file Obsidian wrote with fields CORTEX does not know: opened, changed, the fields stay
    let obsidian = r#"{"nodes":[{"id":"a1","type":"text","text":"From Obsidian","x":10,"y":20,"width":250,"height":60,"color":"3","styleAttributes":{"shape":"pill"}}],"edges":[],"future":{"v":2}}"#;
    std::fs::write(file_of(&e, &b), obsidian).unwrap();
    let opened = canvas::open(&c, &e.vault, &b, 2).unwrap();
    assert_eq!(opened.cards.len(), 1);
    assert_eq!(opened.problems, Vec::<String>::new());
    canvas::group(&c, &e.vault, &b, &["a1".into()], "Kept", 3).unwrap();
    let after: Value =
        serde_json::from_str(&std::fs::read_to_string(file_of(&e, &b)).unwrap()).unwrap();
    assert_eq!(after["future"], json!({"v": 2}));
    let a1 = after["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "a1")
        .unwrap();
    assert_eq!(a1["styleAttributes"], json!({"shape": "pill"}));
    assert_eq!(a1["color"], "3");
}

#[test]
fn t02_t04_arrows_become_links_and_cards_leave_only_the_board() {
    let e = env();
    let a = note(&e, "Tauri", "Small bundle.");
    let b2 = note(&e, "Electron", "Big bundle.");
    let one = board(&e, "One");
    let two = board(&e, "Two");
    let add = |id: &str| {
        with_tx(&e, |tx, l| {
            canvas::add_cards(
                tx,
                l,
                &e.vault,
                id,
                &[
                    NewCard::Object(ObjectRef::new("note", &a).unwrap()),
                    NewCard::Object(ObjectRef::new("note", &b2).unwrap()),
                ],
                None,
                None,
                By::Person,
            )
            .unwrap()
        })
    };
    let k1 = add(&one);
    let k2 = add(&two);
    let c = e.rec.db.writer();
    let arrow = canvas::add_arrow(
        &c,
        &e.vault,
        &one,
        &k1[0],
        &k1[1],
        None,
        None,
        By::Person,
        1,
    )
    .unwrap();
    let link = arrow.link_id.clone().unwrap();
    let rel: (String, String) = c
        .query_row(
            "SELECT rel, origin FROM links WHERE id = ?1",
            [&link],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(rel, ("relates_to".into(), "canvas".into()));
    canvas::set_rel(&c, &e.vault, &one, &arrow.id, "contradicts", 2).unwrap();
    let rel: String = c
        .query_row("SELECT rel FROM links WHERE id = ?1", [&link], |r| r.get(0))
        .unwrap();
    assert_eq!(rel, "contradicts");
    // the same pair on the second board stands for the same link
    let arrow2 = canvas::add_arrow(
        &c,
        &e.vault,
        &two,
        &k2[0],
        &k2[1],
        None,
        None,
        By::Person,
        3,
    )
    .unwrap();
    canvas::set_rel(&c, &e.vault, &two, &arrow2.id, "contradicts", 4).unwrap();
    assert_eq!(
        canvas::open(&c, &e.vault, &two, 5).unwrap().arrows[0]
            .link_id
            .as_deref(),
        Some(link.as_str())
    );
    // test 4: a card leaves the board, the note stays
    canvas::remove_cards(&c, &e.vault, &one, &[k1[1].clone()], 6).unwrap();
    let notes: i64 = c
        .query_row("SELECT count(*) FROM notes WHERE id = ?1", [&b2], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(notes, 1);
    assert!(
        canvas::open(&c, &e.vault, &one, 7)
            .unwrap()
            .arrows
            .is_empty(),
        "its arrow left with it"
    );
    let links: i64 = c
        .query_row("SELECT count(*) FROM links WHERE id = ?1", [&link], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(links, 1, "the link stays when only the card goes");
    // Remove link everywhere: the link and every arrow for it
    let removed = canvas::remove_arrow(&c, &e.vault, &two, &arrow2.id, true, 8).unwrap();
    assert!(removed >= 1);
    let links: i64 = c
        .query_row("SELECT count(*) FROM links WHERE id = ?1", [&link], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(links, 0);
}

#[test]
fn t03_a_note_card_on_two_boards_shows_the_new_text_at_once() {
    let e = env();
    let n = note(&e, "Roadmap", "Ship the beta in March.");
    let (b1, b2) = (board(&e, "A"), board(&e, "B"));
    for b in [&b1, &b2] {
        with_tx(&e, |tx, l| {
            canvas::add_cards(
                tx,
                l,
                &e.vault,
                b,
                &[NewCard::Object(ObjectRef::new("note", &n).unwrap())],
                None,
                None,
                By::Person,
            )
            .unwrap()
        });
    }
    with_tx(&e, |tx, l| {
        let v: i64 = tx
            .query_row(
                "SELECT current_version FROM notes WHERE id = ?1",
                [&n],
                |r| r.get(0),
            )
            .unwrap();
        cortex_core::alive::write::save(
            tx,
            l,
            Some(&e.vault),
            &n,
            "Roadmap",
            "Ship the beta in May.",
            v,
            false,
            SystemClock.now_ms(),
        )
        .unwrap();
    });
    let c = e.rec.db.writer();
    for b in [&b1, &b2] {
        let o = canvas::open(&c, &e.vault, b, 1).unwrap();
        let live = o.cards[0].live.as_ref().unwrap();
        assert!(live.excerpt.contains("May"), "{live:?}");
        assert_eq!(live.version, 2);
    }
}

#[test]
fn t06_a_change_outside_while_moving_keeps_a_conflict_file_and_asks() {
    let e = env();
    let n = note(&e, "Plan", "Plan text.");
    let b = board(&e, "Plan board");
    with_tx(&e, |tx, l| {
        canvas::add_cards(
            tx,
            l,
            &e.vault,
            &b,
            &[NewCard::Object(ObjectRef::new("note", &n).unwrap())],
            None,
            None,
            By::Person,
        )
        .unwrap()
    });
    let c = e.rec.db.writer();
    let opened = canvas::open(&c, &e.vault, &b, 1).unwrap();
    // Obsidian moves the card meanwhile
    let mut theirs: Value =
        serde_json::from_str(&std::fs::read_to_string(file_of(&e, &b)).unwrap()).unwrap();
    theirs["nodes"][0]["x"] = json!(999);
    std::fs::write(file_of(&e, &b), theirs.to_string()).unwrap();
    // the app saves its own move on top of the version it opened
    let mut ours: format::Doc = serde_json::from_value(opened.doc.unwrap()).unwrap();
    ours.nodes[0].x = 400.0;
    let before = ledger_count(&c);
    let saved =
        canvas::save_layout(&c, &e.vault, &b, &ours, &opened.hash, 1_767_268_800_000).unwrap();
    assert_eq!(
        ledger_count(&c),
        before,
        "a move is layout, no ledger entry"
    );
    let kept = saved.conflict.expect("conflict file");
    assert!(kept.contains(".conflict-2026-01-01"), "{kept}");
    let other: Value =
        serde_json::from_str(&std::fs::read_to_string(e.vault.join(&kept)).unwrap()).unwrap();
    assert_eq!(other["nodes"][0]["x"], 999);
    let now: Value =
        serde_json::from_str(&std::fs::read_to_string(file_of(&e, &b)).unwrap()).unwrap();
    assert_eq!(now["nodes"][0]["x"], 400);
    let kind: String = c
        .query_row(
            "SELECT kind FROM inbox_items WHERE id = ?1",
            [saved.inbox.unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kind, "canvas_conflict");
    // without a change outside: no conflict
    let again = canvas::open(&c, &e.vault, &b, 2).unwrap();
    let doc: format::Doc = serde_json::from_value(again.doc.unwrap()).unwrap();
    assert!(canvas::save_layout(&c, &e.vault, &b, &doc, &again.hash, 3)
        .unwrap()
        .conflict
        .is_none());
}

#[test]
fn t07_a_damaged_board_opens_in_an_error_state_with_line_and_column() {
    let e = env();
    let b = board(&e, "Broken");
    std::fs::write(
        file_of(&e, &b),
        "{\n\t\"nodes\": [\n\t\t{\"id\": \"a\",, \"type\": \"text\"}\n\t]\n}",
    )
    .unwrap();
    let c = e.rec.db.writer();
    let o = canvas::open(&c, &e.vault, &b, 1).unwrap();
    let d = o.damage.expect("damage");
    assert_eq!((d.line, d.column), (3, 14));
    assert!(d.text.contains("\"nodes\""));
    drop(c);
    let err = with_tx(&e, |tx, l| {
        canvas::add_cards(
            tx,
            l,
            &e.vault,
            &b,
            &[NewCard::Text("x".into())],
            None,
            None,
            By::Person,
        )
    });
    assert!(err.unwrap_err().to_string().contains("line 3, column 14"));
}

#[test]
fn t08_fill_from_question_lays_out_phases_and_undo_removes_all() {
    let e = env();
    let c = e.rec.db.writer();
    let prj = cortex_core::ids::new_id("prj");
    c.execute("INSERT INTO projects(id, name, slug, created_by, created_at) VALUES (?1, 'Fog Atlas', 'fog-atlas', 'user', 0)", [&prj]).unwrap();
    let t0 = 1_767_268_800_000i64;
    // three bursts of work with pauses of more than 14 days, 80 objects in all
    let mut k = 0;
    for (start, n) in [(0, 30), (40, 30), (90, 20)] {
        for j in 0..n {
            let at = t0 + (start + j / 3) * DAY;
            let id = cortex_core::ids::new_id("note");
            c.execute(
                "INSERT INTO notes(id, title, slug, body_md, origin, project_id, created_at, updated_at, created_by) VALUES (?1, ?2, ?3, 'Body', 'human', ?4, ?5, ?5, 'user')",
                params![id, format!("Atlas note {k}"), format!("atlas-{k}"), prj, at],
            )
            .unwrap();
            k += 1;
        }
    }
    drop(c);
    let b = board(&e, "Fog Atlas");
    let c = e.rec.db.writer();
    let p = fill::preview(
        &c,
        &e.vault,
        &b,
        "Lay out everything about Fog Atlas, sorted by phase",
        None,
        "user",
        1,
    )
    .unwrap();
    assert!(
        p.cards.len() <= 60 && p.cards.len() == 60,
        "{}",
        p.cards.len()
    );
    assert_eq!(p.found, 80);
    assert!(p.groups.len() >= 2, "{:?}", p.groups);
    assert!(p
        .groups
        .iter()
        .all(|g| g["label"].as_str().unwrap().starts_with("Phase ")));
    assert!(p.text.ends_with("phases"), "{}", p.text);
    // the preview is not in the file yet
    assert_eq!(canvas::open(&c, &e.vault, &b, 2).unwrap().cards.len(), 0);
    let kept = fill::keep(&c, &e.vault, &b, &p.fill_id, None, 3).unwrap();
    assert_eq!(kept["kept"], 60);
    let o = canvas::open(&c, &e.vault, &b, 4).unwrap();
    assert_eq!(o.cards.iter().filter(|x| x.kind != "group").count(), 60);
    assert!(o.cards.iter().all(|x| x.created_by == "ai"));
    let banner = o.banner.unwrap();
    assert!(
        banner["text"]
            .as_str()
            .unwrap()
            .starts_with("Laid out by rules: 60 cards in"),
        "{banner}"
    );
    // no model ran, and the proposal says so (critic 8A P4, D-081)
    assert_eq!(p.model["made"]["by"], "rules");
    assert!(p.model["made"]["note"]
        .as_str()
        .unwrap()
        .starts_with("Laid out by rules"));
    let gone = fill::undo(&c, &e.vault, &b, &p.fill_id, 5).unwrap();
    assert!(gone >= 60);
    let o = canvas::open(&c, &e.vault, &b, 6).unwrap();
    assert!(o.cards.is_empty() && o.arrows.is_empty() && o.banner.is_none());
    // critic 8A C3: keep, then Arrange by phase draws its frames; a new preview lies beside
    // everything on the board, frames included, so its phase headings stand over nothing; Undo
    // takes the frames Arrange drew around the fill's cards too
    let p = fill::preview(
        &c,
        &e.vault,
        &b,
        "Lay out everything about Fog Atlas",
        None,
        "user",
        7,
    )
    .unwrap();
    fill::keep(&c, &e.vault, &b, &p.fill_id, None, 8).unwrap();
    canvas::arrange(&c, &e.vault, &b, "phase", 9).unwrap();
    let o = canvas::open(&c, &e.vault, &b, 10).unwrap();
    assert!(o.cards.iter().filter(|x| x.kind == "group").count() >= 2);
    let q = fill::preview(
        &c,
        &e.vault,
        &b,
        "Lay out everything about Fog Atlas",
        None,
        "user",
        11,
    )
    .unwrap();
    let right = o
        .cards
        .iter()
        .map(|n| n.x + n.width)
        .fold(f64::NEG_INFINITY, f64::max);
    for g in &q.groups {
        let gx = g["x"].as_f64().unwrap();
        assert!(
            gx >= right,
            "a preview frame at {gx} overlaps the board up to {right}"
        );
    }
    fill::discard(&c, &b, &q.fill_id, 12).unwrap();
    fill::undo(&c, &e.vault, &b, &p.fill_id, 13).unwrap();
    let o = canvas::open(&c, &e.vault, &b, 14).unwrap();
    assert!(
        o.cards.is_empty(),
        "frames left behind: {:?}",
        o.cards.iter().map(|x| &x.label).collect::<Vec<_>>()
    );
}

const STANDARD: &[(&str, &[(&str, &str)])] = &[
    (
        "Person",
        &[
            ("role", "text"),
            ("organization", "entity_ref"),
            ("relationship", "select"),
            ("first_met", "date"),
            ("last_contact", "rollup"),
            ("email", "text"),
            ("notes_count", "rollup"),
        ],
    ),
    (
        "Project",
        &[
            ("status", "select"),
            ("started", "date"),
            ("ended", "date"),
            ("space", "select"),
            ("goal", "text"),
            ("decisions", "rollup"),
            ("open_directions", "rollup"),
        ],
    ),
    (
        "Book",
        &[
            ("author", "entity_ref"),
            ("status", "select"),
            ("started", "date"),
            ("finished", "date"),
            ("rating", "rating"),
            ("highlights", "rollup"),
            ("isbn", "text"),
        ],
    ),
    (
        "Film",
        &[
            ("director", "entity_ref"),
            ("year", "number"),
            ("watched", "date"),
            ("rating", "rating"),
            ("duration", "duration"),
        ],
    ),
    (
        "Company",
        &[
            ("industry", "text"),
            ("website", "url"),
            ("relationship", "select"),
            ("people", "rollup"),
        ],
    ),
    (
        "Meeting",
        &[
            ("date", "datetime"),
            ("participants", "entity_ref"),
            ("project", "entity_ref"),
            ("decisions", "rollup"),
            ("tasks", "rollup"),
            ("recording", "checkbox"),
        ],
    ),
    (
        "Idea",
        &[
            ("status", "select"),
            ("first_seen", "date"),
            ("space", "select"),
            ("outcome", "text"),
        ],
    ),
    (
        "Task",
        &[
            ("due", "date"),
            ("status", "select"),
            ("origin", "entity_ref"),
        ],
    ),
    (
        "Article",
        &[
            ("url", "url"),
            ("author", "entity_ref"),
            ("saved", "date"),
            ("read", "checkbox"),
            ("highlights", "rollup"),
        ],
    ),
    (
        "Place",
        &[
            ("kind", "select"),
            ("country", "text"),
            ("visits", "rollup"),
        ],
    ),
    (
        "Tool",
        &[
            ("category", "select"),
            ("adopted", "date"),
            ("dropped", "date"),
            ("verdict", "select"),
        ],
    ),
    (
        "Concept",
        &[
            ("definition", "text"),
            ("field", "text"),
            ("related", "entity_ref"),
        ],
    ),
];

#[test]
fn t09_the_twelve_standard_types_have_the_fields_of_the_spec() {
    let e = env();
    let c = e.rec.db.writer();
    let all = types::list(&c).unwrap();
    let standard: Vec<&types::TypeInfo> = all.iter().filter(|t| t.standard).collect();
    assert_eq!(standard.len(), 12);
    for (i, (label, fields)) in STANDARD.iter().enumerate() {
        let t = standard[i];
        assert_eq!(t.label, *label);
        assert_eq!(t.mark.chars().count(), 1);
        let got: Vec<(&str, &str)> = t
            .fields
            .iter()
            .map(|f| (f.key.as_str(), f.field_type.as_str()))
            .collect();
        assert_eq!(got, fields.to_vec(), "{label}");
    }
    let email = types::field(&c, "person", "email").unwrap();
    assert!(email.sensitive && !email.ai_fill);
    let status = types::field(&c, "book", "status").unwrap();
    assert_eq!(status.choices, vec!["want", "reading", "read", "abandoned"]);
    assert_eq!(
        types::field(&c, "concept", "related")
            .unwrap()
            .ref_type
            .as_deref(),
        Some("concept")
    );
    assert!(types::field(&c, "concept", "related").unwrap().multiple);
}

fn book(e: &Env, name: &str) -> String {
    with_tx(e, |tx, l| {
        values::create_entity(tx, l, "Book", name, values::Who::Person).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    })
}

fn person(e: &Env, name: &str) -> String {
    with_tx(e, |tx, l| {
        values::create_entity(tx, l, "Person", name, values::Who::Person).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    })
}

#[test]
fn t10_t11_suggestions_follow_the_thresholds_and_never_replace_the_person() {
    let e = env();
    let dune = book(&e, "Dune");
    let now = SystemClock.now_ms();
    let c = e.rec.db.writer();
    let s = values::suggest(&c, &dune, "status", &json!("reading"), 0.7, &[], false, now).unwrap();
    let values::Suggested::Asked { inbox, .. } = s else {
        panic!("{s:?}")
    };
    let kind: String = c
        .query_row(
            "SELECT kind FROM inbox_items WHERE id = ?1",
            [&inbox],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kind, "field_suggestion");
    let row = &query::run(
        &c,
        &query::Query {
            q: "type:Book".into(),
            ..Default::default()
        },
        "2026-12-06".parse().unwrap(),
    )
    .unwrap()
    .rows[0];
    assert!(row.cells["status"].value.is_null());
    assert_eq!(
        row.cells["status"].ghost.as_ref().unwrap().display,
        "reading"
    );
    let s = values::suggest(
        &c,
        &dune,
        "isbn",
        &json!("978-0441013593"),
        0.85,
        &[],
        false,
        now,
    )
    .unwrap();
    assert!(matches!(s, values::Suggested::Set { .. }), "{s:?}");
    let src: String = c.query_row(
        "SELECT v.source FROM entity_field_values v JOIN entity_type_fields f ON f.id = v.field_id WHERE v.entity_id = ?1 AND f.field_key = 'isbn' AND v.status = 'accepted'",
        [&dune],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(src, "ai");
    assert_eq!(
        values::suggest(
            &c,
            &dune,
            "started",
            &json!("2026-01-02"),
            0.5,
            &[],
            false,
            now
        )
        .unwrap(),
        values::Suggested::Dropped
    );
    // the person's own opinion (a rating) takes no suggestion
    assert!(values::suggest(&c, &dune, "rating", &json!(4), 0.9, &[], false, now).is_err());
    drop(c);
    // test 11: the person's value, then the job reads evidence that says otherwise
    with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &dune,
            "status",
            &json!("read"),
            None,
            values::Who::Person,
        )
        .unwrap()
    });
    let r = entry(
        &e,
        "dune-1",
        "Dune status: abandoned. Too long for now.",
        None,
    );
    {
        let c = e.rec.db.writer();
        c.execute("INSERT INTO entity_mentions(entity_id, record_id, start_char, end_char, created_at) VALUES (?1, ?2, 0, 4, ?3)", params![dune, r, now]).unwrap();
        let rep = cortex_core::collections::fill::fill_fields(&c, "book", None, now).unwrap();
        assert_eq!(rep.kept_persons, 1, "{rep:?}");
    }
    let c = e.rec.db.writer();
    let h = values::history(&c, &dune, "status").unwrap();
    let current = h.iter().find(|x| x.current).unwrap();
    assert_eq!(
        (current.value.clone(), current.source.as_str()),
        (json!("read"), "user")
    );
    // a rejected suggestion does not come back
    let s = values::suggest(
        &c,
        &dune,
        "finished",
        &json!("2026-11-30"),
        0.7,
        &[],
        false,
        now,
    )
    .unwrap();
    let values::Suggested::Asked { id, .. } = s else {
        panic!("{s:?}")
    };
    values::reject(&c, &id, now).unwrap();
    assert_eq!(
        values::suggest(
            &c,
            &dune,
            "finished",
            &json!("2026-11-30"),
            0.7,
            &[],
            false,
            now
        )
        .unwrap(),
        values::Suggested::Rejected
    );
    // a sensitive field takes no suggestion at all
    let ada = {
        drop(c);
        person(&e, "Ada Example")
    };
    let c = e.rec.db.writer();
    assert!(values::suggest(
        &c,
        &ada,
        "email",
        &json!("ada@example.org"),
        0.99,
        &[],
        false,
        now
    )
    .is_err());
}

#[test]
fn t12_a_changed_role_closes_the_old_value_and_keeps_the_history() {
    let e = env();
    let ada = person(&e, "Ada Example");
    let t1 = 1_735_689_600_000; // 2025-01-01
    let t2 = 1_767_225_600_000; // 2026-01-01
    with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &ada,
            "role",
            &json!("Designer"),
            Some(t1),
            values::Who::Person,
        )
        .unwrap()
    });
    with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &ada,
            "role",
            &json!("Head of Design"),
            Some(t2),
            values::Who::Person,
        )
        .unwrap()
    });
    let c = e.rec.db.writer();
    let h = values::history(&c, &ada, "role").unwrap();
    assert_eq!(h.len(), 2);
    let (new, old) = (&h[0], &h[1]);
    assert_eq!(
        (
            new.display.as_str(),
            new.current,
            new.valid_from,
            new.valid_to
        ),
        ("Head of Design", true, Some(t2), None)
    );
    assert_eq!(
        (old.display.as_str(), old.current, old.valid_to),
        ("Designer", false, Some(t2))
    );
    let row = &query::run(
        &c,
        &query::Query {
            q: "type:Person".into(),
            ..Default::default()
        },
        "2026-12-06".parse().unwrap(),
    )
    .unwrap()
    .rows[0];
    assert_eq!(row.cells["role"].display, "Head of Design");
    assert!(row.cells["role"].has_history);
}

#[test]
fn t13_the_filter_finds_exactly_the_expected_books() {
    let e = env();
    let ursula = person(&e, "Ursula K. Le Guin");
    let frank = person(&e, "Frank Herbert");
    let fixture = [
        ("The Dispossessed", "reading", 5, &ursula),
        ("The Left Hand of Darkness", "reading", 4, &ursula),
        ("Earthsea", "reading", 3, &ursula),
        ("Dune", "reading", 4, &frank),
        ("Children of Dune", "read", 5, &frank),
        ("Lathe of Heaven", "want", 5, &ursula),
    ];
    for (name, status, rating, author) in fixture {
        let id = book(&e, name);
        with_tx(&e, |tx, l| {
            values::set(
                tx,
                l,
                &id,
                "status",
                &json!(status),
                None,
                values::Who::Person,
            )
            .unwrap();
            values::set(
                tx,
                l,
                &id,
                "rating",
                &json!(rating),
                None,
                values::Who::Person,
            )
            .unwrap();
            values::set(
                tx,
                l,
                &id,
                "author",
                &json!({"entity_id": author}),
                None,
                values::Who::Person,
            )
            .unwrap();
        });
    }
    let c = e.rec.db.writer();
    let today: jiff::civil::Date = "2026-12-06".parse().unwrap();
    let names = |q: &str, sort: &[&str]| -> Vec<String> {
        query::run(
            &c,
            &query::Query {
                q: q.into(),
                sort: sort.iter().map(|s| (*s).to_string()).collect(),
                ..Default::default()
            },
            today,
        )
        .unwrap()
        .rows
        .into_iter()
        .map(|r| r.name)
        .collect()
    };
    assert_eq!(
        names("type:Book status:reading rating>=4", &[]),
        ["Dune", "The Dispossessed", "The Left Hand of Darkness"]
    );
    assert_eq!(
        names(
            "type:Book status:reading rating>=4 author:\"Ursula\"",
            &["rating:desc"]
        ),
        ["The Dispossessed", "The Left Hand of Darkness"]
    );
    assert_eq!(
        names("type:Book -status:reading", &[]),
        ["Children of Dune", "Lathe of Heaven"]
    );
    assert_eq!(names("type:Book dune", &[]), ["Children of Dune", "Dune"]);
    // rollups: how many books name each person as author (02 §4.2, count)
    let f = types::add_field(&c, "Person", &types::NewField {
        label: "Books written".into(),
        field_type: "rollup".into(),
        options: json!({"rollup": {"of": "refs", "type": "book", "field": "author", "agg": "count"}}),
        ..Default::default()
    }).unwrap();
    let people = query::run(
        &c,
        &query::Query {
            q: "type:Person".into(),
            sort: vec![format!("{}:desc", f.key)],
            ..Default::default()
        },
        today,
    )
    .unwrap();
    assert_eq!(people.rows[0].name, "Ursula K. Le Guin");
    assert_eq!(people.rows[0].cells[&f.key].value, json!(4.0));
    // sum: the ratings of each author's books
    let s = types::add_field(&c, "Person", &types::NewField {
        label: "Stars".into(),
        field_type: "rollup".into(),
        options: json!({"rollup": {"of": "refs", "type": "book", "field": "author", "agg": "sum", "value": "rating"}}),
        ..Default::default()
    }).unwrap();
    let people = query::run(
        &c,
        &query::Query {
            q: "type:Person".into(),
            ..Default::default()
        },
        today,
    )
    .unwrap();
    let frank_row = people
        .rows
        .iter()
        .find(|r| r.name == "Frank Herbert")
        .unwrap();
    assert_eq!(frank_row.cells[&s.key].value, json!(9.0));
    // exports
    let a = query::run(
        &c,
        &query::Query {
            q: "type:Book status:reading rating>=4".into(),
            ..Default::default()
        },
        today,
    )
    .unwrap();
    let csv = query::export(&a, "csv").unwrap();
    assert!(csv.starts_with("Name,Author,Status,Started,Finished,Rating,Highlights,ISBN\nDune,Frank Herbert,reading,,,4/5,0,"), "{csv}");
    assert!(query::export(&a, "md")
        .unwrap()
        .contains("| Dune | Frank Herbert |"));
    assert_eq!(
        serde_json::from_str::<Value>(&query::export(&a, "json").unwrap()).unwrap()["rows"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn t14_a_board_column_change_is_sealed_a_position_is_not() {
    let e = env();
    let dune = book(&e, "Dune");
    let c0 = ledger_count(&e.rec.db.writer());
    let r = with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &dune,
            "status",
            &json!("reading"),
            None,
            values::Who::Person,
        )
        .unwrap()
    });
    assert!(r.changed && r.ledger_seq.is_some());
    let c = e.rec.db.writer();
    assert_eq!(ledger_count(&c), c0 + 1);
    let op: String = c
        .query_row(
            "SELECT op FROM ledger_entries WHERE seq = ?1",
            [r.ledger_seq.unwrap() as i64],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(op, "add");
    drop(c);
    let r2 = with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &dune,
            "status",
            &json!("read"),
            None,
            values::Who::Person,
        )
        .unwrap()
    });
    let c = e.rec.db.writer();
    let (op, refers): (String, Option<i64>) = c
        .query_row(
            "SELECT op, refers_to_seq FROM ledger_entries WHERE seq = ?1",
            [r2.ledger_seq.unwrap() as i64],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (op.as_str(), refers),
        ("amend", Some(r.ledger_seq.unwrap() as i64))
    );
    assert_eq!(ledger_count(&c), c0 + 2);
    drop(c);
    // the same column again (a card moved within its column): nothing
    let r3 = with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &dune,
            "status",
            &json!("read"),
            None,
            values::Who::Person,
        )
        .unwrap()
    });
    assert!(!r3.changed);
    assert_eq!(ledger_count(&e.rec.db.writer()), c0 + 2);
}

#[test]
fn t15_frontmatter_changed_in_obsidian_becomes_the_persons_value() {
    let e = env();
    let dune = book(&e, "Dune");
    let frank = person(&e, "Frank Herbert");
    with_tx(&e, |tx, l| {
        values::set(
            tx,
            l,
            &dune,
            "status",
            &json!("reading"),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            tx,
            l,
            &dune,
            "author",
            &json!({"entity_id": frank}),
            None,
            values::Who::Person,
        )
        .unwrap();
    });
    let rel = cvault::write(&e.rec.db.writer(), &e.vault, &dune).unwrap();
    assert_eq!(rel, "Cortex/Collections/books/dune.md");
    let path = e.vault.join(&rel);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("cortex_id: ent_")
            && text.contains("type: Book")
            && text.contains("author: \"[[Frank Herbert]]\""),
        "{text}"
    );
    std::fs::write(
        &path,
        text.replace("status: reading", "status: read")
            .replace("type: Book\n", "type: Book\nrating: 5\n"),
    )
    .unwrap();
    let rep = cvault::sync_back(&e.rec.db, &SystemClock, &e.vault).unwrap();
    assert_eq!(rep.changed, 2, "{rep:?}");
    let c = e.rec.db.writer();
    for (k, want) in [("status", json!("read")), ("rating", json!(5))] {
        let h = values::history(&c, &dune, k).unwrap();
        let cur = h.iter().find(|x| x.current).unwrap();
        assert_eq!(
            (cur.value.clone(), cur.source.as_str()),
            (want, "user"),
            "{k}"
        );
        assert!(cur.record_id.is_some(), "sealed");
    }
    // reading the same file again changes nothing
    drop(c);
    assert_eq!(
        cvault::sync_back(&e.rec.db, &SystemClock, &e.vault)
            .unwrap()
            .changed,
        0
    );
}

#[test]
fn t16_t17_t18_blocks_are_sealed_once_unchanged_never_and_references_follow() {
    let e = env();
    let n = note(&e, "Outline", "- first point\n- second point\n  - detail\n");
    let c = e.rec.db.writer();
    let o = outline::set_mode(&c, Some(&e.vault), &n, "outline", 1).unwrap();
    assert_eq!(o.blocks.len(), 3);
    assert_eq!(o.blocks[2].depth, 1);
    let first = o.blocks[0].id.clone();
    drop(c);
    // test 16: 200 characters committed after the pause: exactly one entry
    let typed: String = "abcdefghij".repeat(20);
    let before = ledger_count(&e.rec.db.writer());
    let k = with_tx(&e, |tx, l| {
        outline::commit(tx, l, Some(&e.vault), &first, &typed, outline::Who::Person).unwrap()
    });
    assert!(k.changed && k.version == 1);
    assert_eq!(ledger_count(&e.rec.db.writer()), before + 1);
    // test 17: blur without a change: nothing
    let k2 = with_tx(&e, |tx, l| {
        outline::commit(tx, l, Some(&e.vault), &first, &typed, outline::Who::Person).unwrap()
    });
    assert!(!k2.changed);
    assert_eq!(ledger_count(&e.rec.db.writer()), before + 1);
    // the file has the block id once the block is dated
    let file = std::fs::read_to_string(
        e.vault.join(
            e.rec
                .db
                .writer()
                .query_row("SELECT file_path FROM notes WHERE id = ?1", [&n], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
        ),
    )
    .unwrap();
    assert!(
        file.contains(&format!("- {typed} ^{}", outline::file_id(&first))),
        "{file}"
    );
    // test 18: another block embeds the first; the first changes
    let other = note(&e, "Other", "x");
    let emb = with_tx(&e, |tx, l| {
        outline::append(
            tx,
            l,
            Some(&e.vault),
            &other,
            &format!("See !(({first}))"),
            None,
            outline::Who::Person,
        )
        .unwrap()
    });
    let k3 = with_tx(&e, |tx, l| {
        outline::commit(
            tx,
            l,
            Some(&e.vault),
            &first,
            "the first point, sharpened",
            outline::Who::Person,
        )
        .unwrap()
    });
    assert_eq!(k3.version, 2);
    let c = e.rec.db.writer();
    let v = outline::get_block(&c, &first, None).unwrap();
    assert_eq!(v.text, "the first point, sharpened");
    assert!(
        v.edited
            .as_deref()
            .is_some_and(|x| x.starts_with("edited ")),
        "{v:?}"
    );
    assert_eq!(v.referenced_by, 1);
    assert_eq!(outline::get_block(&c, &first, Some(1)).unwrap().text, typed);
    let (op, refers): (String, Option<i64>) = c
        .query_row(
            "SELECT op, refers_to_seq FROM ledger_entries WHERE seq = ?1",
            [k3.seq.unwrap() as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (op.as_str(), refers),
        ("amend", Some(k.seq.unwrap() as i64))
    );
    // the embedding block's file names the note and block as Obsidian does
    let ofile = std::fs::read_to_string(
        e.vault.join(
            c.query_row("SELECT file_path FROM notes WHERE id = ?1", [&other], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
        ),
    )
    .unwrap();
    assert!(
        ofile.contains(&format!("![[Outline#^{}]]", outline::file_id(&first))),
        "{ofile}"
    );
    assert_eq!(outline::load(&c, &n).unwrap().blocks[0].referenced_by, 1);
    // MCP append is the agent's: author machine
    drop(c);
    let m = with_tx(&e, |tx, l| {
        outline::append(
            tx,
            l,
            None,
            &n,
            "from an agent",
            None,
            outline::Who::Agent("claude-code"),
        )
        .unwrap()
    });
    let author: String = e
        .rec
        .db
        .writer()
        .query_row(
            "SELECT author FROM records WHERE id = ?1",
            [m.record_id.unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(author, "machine");
    let _ = emb;
    // moving is structure: no entry
    let c = e.rec.db.writer();
    let before = ledger_count(&c);
    let second = outline::load(&c, &n).unwrap().blocks[1].id.clone();
    outline::indent(&c, Some(&e.vault), &second, 2).unwrap();
    outline::shift(&c, Some(&e.vault), &second, true, 3).unwrap();
    assert_eq!(ledger_count(&c), before);
}

#[test]
fn t19_migration_from_the_last_phase_keeps_every_value_and_the_ledger_blocks() {
    use sha2::Digest;
    let dir = tempfile::Builder::new()
        .prefix("m")
        .tempdir_in(base())
        .unwrap();
    let path = dir.path().join("cortex.db");
    let key = [7u8; 32];
    let blocks_before: String;
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch(&format!(
            "PRAGMA key = \"x'{}'\"; PRAGMA cipher_compatibility = 4; PRAGMA foreign_keys = ON;",
            hex::encode(key)
        ))
        .unwrap();
        c.execute_batch("CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, checksum BLOB NOT NULL, applied_at INTEGER NOT NULL, duration_ms INTEGER NOT NULL, app_version TEXT NOT NULL) STRICT;").unwrap();
        for (v, name, sql) in cortex_core::db::MIGRATIONS.iter().filter(|m| m.0 <= 51) {
            c.execute_batch(sql).unwrap();
            c.execute(
                "INSERT INTO schema_migrations VALUES (?1, ?2, ?3, 0, 0, 'test')",
                params![v, name, sha2::Sha256::digest(sql.as_bytes()).to_vec()],
            )
            .unwrap();
        }
        c.execute("INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at) VALUES ('ent_00000000000000000000000001', 'book', 'Dune', 'dune', 'user', 0, 0)", []).unwrap();
        c.execute("INSERT INTO entity_field_values(entity_id, field_id, value_json, set_by, confidence, updated_at) VALUES ('ent_00000000000000000000000001', 'fdef_00000000000000000000000003', '\"reading\"', 'user', NULL, 5), ('ent_00000000000000000000000001', 'fdef_00000000000000000000000002', '1965', 'ai', 0.9, 6)", []).unwrap();
        let n: i64 = c
            .query_row("SELECT count(*) FROM entities", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        blocks_before = c
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'blocks'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap();
    }
    let db = cortex_core::db::Db::open(&path, &key).unwrap();
    let c = db.writer();
    // test 19: the outline blocks are `note_blocks`; the daily seals `blocks` stay as they were
    let blocks_after: String = c
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'blocks'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blocks_after, blocks_before);
    let nb: String = c
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'note_blocks'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(nb.contains("note_id") && nb.contains("parent_id"));
    let cols: Vec<String> = c
        .prepare("SELECT name FROM pragma_table_info('note_blocks')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        ["text", "version_no", "last_seq", "record_id"]
            .iter()
            .all(|k| cols.iter().any(|c| c == k)),
        "{cols:?}"
    );
    let rows: Vec<(String, String, String, String)> = c
        .prepare("SELECT field_id, value_json, source, status FROM entity_field_values ORDER BY recorded_at")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2, "counts before = after");
    assert_eq!(
        rows[0],
        (
            "fdef_00000000000000000000000003".into(),
            "\"reading\"".into(),
            "user".into(),
            "accepted".into()
        )
    );
    // a field §4.3 does not have stays while a value uses it
    assert!(types::field(&c, "book", "year").is_ok());
    assert_eq!(
        types::list(&c)
            .unwrap()
            .iter()
            .filter(|t| t.standard)
            .count(),
        12
    );
}

#[test]
fn a_resolved_selection_is_capped_with_the_spec_notice_and_hashed() {
    let e = env();
    let c = e.rec.db.writer();
    let ids: Vec<ObjectRef> = (0..5_010)
        .map(|i| ObjectRef::new("record", &format!("rec_{i}")).unwrap())
        .collect();
    let r =
        cortex_core::superset::resolve(&c, &cortex_core::superset::Selection::Ids { ids }).unwrap();
    assert_eq!((r.refs.len(), r.total), (5_000, 5_010));
    assert_eq!(r.notice.as_deref(), Some("Selection is large (5,010 entries). Narrow it or let CORTEX pick the 5,000 most relevant."));
    assert_eq!(r.hash.len(), 64);
    // a forgotten entry on a card is a tombstone, not an error
    let l = cortex_core::superset::live(&c, &ObjectRef::new("record", "rec_gone").unwrap(), None)
        .unwrap();
    assert_eq!(l.tombstone.as_deref(), Some("Not in the record any more"));
}

fn _unused(_: &Path) {}
