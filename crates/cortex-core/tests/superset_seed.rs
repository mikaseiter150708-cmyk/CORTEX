//! Demo record of the phase-8 superset items (Canvas board, Collections, Outliner) for screenshots
//! and the films — never a real record. On top of the demo corpus of the invented person: notes,
//! decisions and lessons of the invented project "Atlas sync engine" across three phases, a few
//! boards (one with a kept fill, one damaged, one with 5,000 cards for the frame-time measurement),
//! typed entities with values, history and suggestions with evidence, and a note in outline mode
//! with references and an embed. Everything is invented.
//!
//! `CORTEX_SUPERSET_SEED_HOME=<empty folder> CORTEX_DEMO_CORPUS=<…>/demo/out/corpus.ndjson \
//!  cargo test -p cortex-core --test superset_seed -- --ignored`, then run the service on that folder.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "a test that writes a demo record"
)]

use cortex_core::canvas::{self, fill, format, By, NewCard};
use cortex_core::clock::{Clock, SystemClock};
use cortex_core::collections::{values, vault as cvault};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::outline;
use cortex_core::superset::ObjectRef;
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::json;
use std::path::Path;

const DAY: i64 = 86_400_000;

fn tx<T>(rec: &cortex_core::Record, f: impl FnOnce(&Connection, &Ledger<'_>) -> T) -> T {
    let mut w = rec.db.writer();
    let t = w
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&t, &SystemClock).unwrap();
    let out = f(&t, &l);
    t.commit().unwrap();
    out
}

fn entry(rec: &cortex_core::Record, ext: &str, text: &str, at: i64) -> String {
    tx(rec, |t, l| {
        let src = cortex_core::record::ensure_source(
            t,
            "quick_capture",
            "Quick capture",
            None,
            SystemClock.now_ms(),
        )
        .unwrap();
        store_batch(
            t,
            l,
            &src,
            "quick_capture",
            "capture",
            &NormConversation {
                external_id: format!("seed-{ext}"),
                title: Some("Reading log".into()),
                ..NormConversation::default()
            },
            &[NormMessage {
                external_id: ext.into(),
                speaker: "user".into(),
                author: "human".into(),
                text: text.into(),
                claimed_at_ms: Some(at),
                ..NormMessage::default()
            }],
            Capture::Import,
        )
        .unwrap()
        .ids
        .first()
        .cloned()
        .unwrap_or_default()
    })
}

#[test]
#[ignore = "writes a demo record folder for a development service"]
fn seed_superset_demo_record() {
    let Ok(home) = std::env::var("CORTEX_SUPERSET_SEED_HOME") else {
        return;
    };
    let corpus = std::env::var("CORTEX_DEMO_CORPUS").expect("CORTEX_DEMO_CORPUS");
    let clock = SystemClock;
    let rec = cortex_core::Record::open(Some(Path::new(&home)), &KeySource::File, &clock).unwrap();
    let have: i64 = rec
        .db
        .writer()
        // the demo corpus, unless it is in already (a record seeded before by another phase-8 seed
        // has entries of its own, but not the corpus: scripts/p8_one_record.sh)
        .query_row(
            "SELECT count(*) FROM sources WHERE path_or_url LIKE 'demo:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if have == 0 {
        cortex_core::ingest::demo::install(&rec.db, &clock, Path::new(&corpus), 6000).unwrap();
    }
    let vault = Path::new(&home).join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let now = clock.now_ms();
    cortex_core::db::set_setting(
        &rec.db.writer(),
        "vault.path",
        &json!(vault.to_string_lossy()),
        now,
    )
    .unwrap();

    // ---- the project, its notes, decisions and lessons over three phases
    // the demo corpus names its projects by their folder; this one gets its full name
    let prj: String = {
        let c = rec.db.writer();
        let found: Option<String> = c
            .query_row("SELECT id FROM projects WHERE path = '/Users/lena/code/atlas' OR name = 'Atlas sync engine'", [], |r| r.get(0))
            .ok();
        let id = found.unwrap_or_else(|| {
            let id = cortex_core::ids::new_id("prj");
            c.execute("INSERT INTO projects(id, name, slug, created_by, created_at) VALUES (?1, 'Atlas sync engine', 'atlas-sync-engine', 'user', ?2)", params![id, now]).unwrap();
            id
        });
        c.execute(
            "UPDATE projects SET name = 'Atlas sync engine' WHERE id = ?1",
            [&id],
        )
        .unwrap();
        id
    };
    let t0 = now - 200 * DAY;
    let phases: [(i64, &[&str]); 3] = [
        (
            0,
            &[
                "Sync protocol sketch",
                "Conflict rules for offline edits",
                "Why CRDTs for the journal",
                "Vector clocks or hybrid logical clocks",
                "First benchmark: 10k ops",
                "Storage layout v1",
                "Merge test corpus",
                "Notes from the sync talk",
            ],
        ),
        (
            60,
            &[
                "Replication test is slow",
                "Batching writes on the wire",
                "Compression: zstd vs lz4",
                "The 2 a.m. data loss bug",
                "Retry policy",
                "Encryption at rest",
                "Key rotation plan",
                "Beta feedback round 1",
            ],
        ),
        (
            130,
            &[
                "Launch checklist",
                "Pricing for the hosted relay",
                "Docs: getting started",
                "Support rota",
                "Postmortem: relay outage",
                "What we drop for 1.0",
            ],
        ),
    ];
    let mut notes = Vec::new();
    for (start, titles) in phases {
        for (i, t) in titles.iter().enumerate() {
            let at = t0 + (start + i as i64 * 3) * DAY;
            let id = tx(&rec, |c, l| {
                let v = cortex_core::alive::write::create(
                    c,
                    l,
                    t,
                    &format!(
                        "{t}.\n\nWorking note of the Atlas sync engine, written while it happened."
                    ),
                    at,
                )
                .unwrap();
                let id = v["id"].as_str().unwrap().to_string();
                c.execute("UPDATE notes SET project_id = ?2, created_at = ?3, updated_at = ?3 WHERE id = ?1", params![id, prj, at]).unwrap();
                cortex_core::alive::write::write_file(c, &vault, &id).unwrap();
                id
            });
            notes.push(id);
        }
    }
    {
        let c = rec.db.writer();
        for (i, (title, decision)) in [
            ("Wire format", "Use length-prefixed protobuf frames."),
            ("Clock", "Hybrid logical clocks, not vector clocks."),
            ("Compression", "zstd level 3 on batches over 4 KB."),
            (
                "Relay pricing",
                "One flat plan, no free tier for the relay.",
            ),
        ]
        .iter()
        .enumerate()
        {
            let at = t0 + (10 + i as i64 * 45) * DAY;
            c.execute(
                "INSERT INTO decisions(id, title, decision, decided_at, scope, scope_id, created_at, updated_at, created_by) VALUES (?1, ?2, ?3, ?4, 'project', ?5, ?4, ?4, 'user')",
                params![cortex_core::ids::new_id("dec"), title, decision, at, prj],
            )
            .unwrap();
        }
        for (i, rule) in [
            "Run the merge corpus before every release.",
            "Never retry a write without its idempotency key.",
        ]
        .iter()
        .enumerate()
        {
            let at = t0 + (70 + i as i64 * 20) * DAY;
            c.execute(
                "INSERT INTO lessons(id, title, kind, rule, severity, confidence, status, project_id, created_at, updated_at, created_by) VALUES (?1, ?2, 'avoid', ?2, 'high', 0.8, 'active', ?3, ?4, ?4, 'user')",
                params![cortex_core::ids::new_id("les"), rule, prj, at],
            )
            .unwrap();
        }
    }

    // ---- boards
    let research = canvas::create(&rec.db.writer(), &vault, "Atlas research", "user", now)
        .unwrap()
        .id;
    let keys = tx(&rec, |c, l| {
        canvas::add_cards(
            c,
            l,
            &vault,
            &research,
            &[
                NewCard::Object(ObjectRef::new("note", &notes[0]).unwrap()),
                NewCard::Object(ObjectRef::new("note", &notes[3]).unwrap()),
                NewCard::Object(ObjectRef::new("note", &notes[9]).unwrap()),
                NewCard::Text("Open question: do we need the relay at all for two devices?".into()),
                NewCard::Link("https://example.org/hybrid-logical-clocks".into()),
            ],
            Some((0.0, 0.0)),
            Some("Clocks and conflicts"),
            By::Person,
        )
        .unwrap()
    });
    {
        let c = rec.db.writer();
        canvas::add_arrow(
            &c,
            &vault,
            &research,
            &keys[1],
            &keys[0],
            None,
            None,
            By::Person,
            now,
        )
        .unwrap();
        let a = canvas::add_arrow(
            &c,
            &vault,
            &research,
            &keys[2],
            &keys[1],
            None,
            None,
            By::Person,
            now,
        )
        .unwrap();
        canvas::set_rel(&c, &vault, &research, &a.id, "contradicts", now).unwrap();
        canvas::add_arrow(
            &c,
            &vault,
            &research,
            &keys[3],
            &keys[2],
            None,
            None,
            By::Person,
            now,
        )
        .unwrap();
    }
    let phased = canvas::create(&rec.db.writer(), &vault, "Atlas by phase", "user", now)
        .unwrap()
        .id;
    {
        let c = rec.db.writer();
        let p = fill::preview(
            &c,
            &vault,
            &phased,
            "Lay out everything about Atlas sync engine by phase",
            None,
            "user",
            now,
        )
        .unwrap();
        fill::keep(&c, &vault, &phased, &p.fill_id, None, now).unwrap();
    }
    canvas::create(&rec.db.writer(), &vault, "Fill me", "user", now).unwrap();
    let broken = canvas::create(
        &rec.db.writer(),
        &vault,
        "Imported from another app",
        "user",
        now,
    )
    .unwrap();
    std::fs::write(vault.join(&broken.file), "{\n\t\"nodes\": [\n\t\t{\"id\": \"a1\", \"type\": \"text\", \"text\": \"half a board\",, \"x\": 0}\n\t]\n}\n").unwrap();
    let big = canvas::create(&rec.db.writer(), &vault, "Five thousand cards", "user", now).unwrap();
    {
        let mut doc = format::Doc::default();
        for i in 0..5000 {
            let mut rest = serde_json::Map::new();
            rest.insert(
                "text".into(),
                json!(format!(
                    "Card {}\n\nA plain text card of the frame-time board.",
                    i + 1
                )),
            );
            doc.nodes.push(format::Node {
                id: format!("{:016x}", i + 1),
                kind: "text".into(),
                x: f64::from((i % 100) * 280),
                y: f64::from((i / 100) * 180),
                width: 240.0,
                height: 140.0,
                rest,
            });
        }
        std::fs::write(vault.join(&big.file), format::write(&doc)).unwrap();
        canvas::open(&rec.db.writer(), &vault, &big.id, now).unwrap();
    }

    // ---- typed entities
    let person = |name: &str| {
        tx(&rec, |c, l| {
            values::create_entity(c, l, "Person", name, values::Who::Person).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
    };
    let le_guin = person("Ursula K. Le Guin");
    let herbert = person("Frank Herbert");
    let jemisin = person("N. K. Jemisin");
    let chiang = person("Ted Chiang");
    let mara = person("Mara Lind");
    let jonas = person("Jonas Weber");
    let company = |name: &str| {
        tx(&rec, |c, l| {
            values::create_entity(c, l, "Company", name, values::Who::Person).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
    };
    let northwind = company("Northwind Relay AG");
    let quay = company("Quay Studio");
    tx(&rec, |c, l| {
        values::set(
            c,
            l,
            &mara,
            "role",
            &json!("Designer"),
            Some(now - 300 * DAY),
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &mara,
            "role",
            &json!("Head of Design"),
            Some(now - 40 * DAY),
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &mara,
            "organization",
            &json!({"entity_id": quay}),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &mara,
            "relationship",
            &json!("client"),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &jonas,
            "role",
            &json!("Relay operator"),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &jonas,
            "organization",
            &json!({"entity_id": northwind}),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &jonas,
            "relationship",
            &json!("colleague"),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &northwind,
            "industry",
            &json!("Hosting"),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &northwind,
            "relationship",
            &json!("supplier"),
            None,
            values::Who::Person,
        )
        .unwrap();
        values::set(
            c,
            l,
            &quay,
            "relationship",
            &json!("client"),
            None,
            values::Who::Person,
        )
        .unwrap();
    });
    let books: [(&str, &str, i64, &String, &str, &str); 9] = [
        ("The Dispossessed", "reading", 5, &le_guin, "2026-10-02", ""),
        (
            "The Left Hand of Darkness",
            "read",
            5,
            &le_guin,
            "2026-03-11",
            "2026-04-02",
        ),
        (
            "A Wizard of Earthsea",
            "read",
            4,
            &le_guin,
            "2026-05-01",
            "2026-05-20",
        ),
        ("Dune", "reading", 4, &herbert, "2026-11-01", ""),
        ("Children of Dune", "want", 0, &herbert, "", ""),
        (
            "The Fifth Season",
            "read",
            5,
            &jemisin,
            "2026-06-03",
            "2026-07-09",
        ),
        (
            "The Obelisk Gate",
            "abandoned",
            2,
            &jemisin,
            "2026-07-12",
            "",
        ),
        (
            "Stories of Your Life",
            "reading",
            4,
            &chiang,
            "2026-11-20",
            "",
        ),
        ("Exhalation", "want", 0, &chiang, "", ""),
    ];
    let mut dune = String::new();
    for (name, status, rating, author, started, finished) in books {
        let id = tx(&rec, |c, l| {
            values::create_entity(c, l, "Book", name, values::Who::Person).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        });
        if name == "Dune" {
            dune.clone_from(&id);
        }
        tx(&rec, |c, l| {
            values::set(
                c,
                l,
                &id,
                "status",
                &json!(status),
                None,
                values::Who::Person,
            )
            .unwrap();
            values::set(
                c,
                l,
                &id,
                "author",
                &json!({"entity_id": author}),
                None,
                values::Who::Person,
            )
            .unwrap();
            if rating > 0 {
                values::set(
                    c,
                    l,
                    &id,
                    "rating",
                    &json!(rating),
                    None,
                    values::Who::Person,
                )
                .unwrap();
            }
            if !started.is_empty() {
                values::set(
                    c,
                    l,
                    &id,
                    "started",
                    &json!(started),
                    None,
                    values::Who::Person,
                )
                .unwrap();
            }
            if !finished.is_empty() {
                values::set(
                    c,
                    l,
                    &id,
                    "finished",
                    &json!(finished),
                    None,
                    values::Who::Person,
                )
                .unwrap();
            }
        });
    }
    // evidence the fill job reads: a suggestion to check (0.7) and one it sets (0.85)
    let r1 = entry(
        &rec,
        "isbn-1",
        "Bought a used copy of Dune, ISBN: 978-0441013593, for the train.",
        now - 20 * DAY,
    );
    let r2 = entry(
        &rec,
        "film-1",
        "Watched Arrival again tonight, 5/5, still the best first-contact film.",
        now - 9 * DAY,
    );
    let arrival = tx(&rec, |c, l| {
        values::create_entity(c, l, "Film", "Arrival", values::Who::Person).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    });
    let villeneuve = person("Denis Villeneuve");
    let r3 = entry(
        &rec,
        "film-2",
        "Arrival directed by Denis Villeneuve, 1h 56m, year 2016.",
        now - 9 * DAY,
    );
    {
        let c = rec.db.writer();
        for (e, r) in [
            (&dune, &r1),
            (&arrival, &r2),
            (&arrival, &r3),
            (&villeneuve, &r3),
        ] {
            c.execute("INSERT OR IGNORE INTO entity_mentions(entity_id, record_id, start_char, end_char, created_at) VALUES (?1, ?2, 0, 1, ?3)", params![e, r, now]).unwrap();
        }
        let rep = cortex_core::collections::fill::fill_fields(&c, "film", None, now).unwrap();
        assert!(rep.proposed >= 2, "{rep:?}");
        let rep = cortex_core::collections::fill::fill_fields(&c, "book", None, now).unwrap();
        assert!(rep.proposed >= 1, "{rep:?}");
        // a suggestion between 0.6 and 0.8 that waits as a ghost value
        values::suggest(
            &c,
            &dune,
            "finished",
            &json!("2026-12-01"),
            0.7,
            &[values::Quote {
                record_id: r1.clone(),
                start: None,
                end: None,
            }],
            false,
            now,
        )
        .unwrap();
    }
    cvault::write(&rec.db.writer(), &vault, &dune).unwrap();

    // ---- a note in outline mode with references and an embed
    let plan = tx(&rec, |c, l| {
        let v = cortex_core::alive::write::create(c, l, "Atlas launch plan", "- Ship the relay to five beta teams\n  - Each team gets one named contact\n  - Weekly call, 20 minutes\n- Freeze the wire format\n- Write the getting-started guide\n  - Two devices, no relay\n  - Then with the relay\n", now - 6 * DAY).unwrap();
        v["id"].as_str().unwrap().to_string()
    });
    let o = outline::set_mode(&rec.db.writer(), Some(&vault), &plan, "outline", now).unwrap();
    let freeze = o.blocks[3].id.clone();
    tx(&rec, |c, l| {
        outline::commit(
            c,
            l,
            Some(&vault),
            &freeze,
            "Freeze the wire format (protobuf frames)",
            outline::Who::Person,
        )
        .unwrap()
    });
    tx(&rec, |c, l| {
        outline::commit(
            c,
            l,
            Some(&vault),
            &freeze,
            "Freeze the wire format: length-prefixed protobuf frames, version byte first",
            outline::Who::Person,
        )
        .unwrap()
    });
    let checklist = tx(&rec, |c, l| {
        let v = cortex_core::alive::write::create(
            c,
            l,
            "Release checklist",
            "- Run the merge corpus",
            now - 2 * DAY,
        )
        .unwrap();
        v["id"].as_str().unwrap().to_string()
    });
    tx(&rec, |c, l| {
        outline::append(
            c,
            l,
            Some(&vault),
            &checklist,
            &format!("Before tagging: !(({freeze}))"),
            None,
            outline::Who::Person,
        )
        .unwrap();
        outline::append(
            c,
            l,
            Some(&vault),
            &checklist,
            &format!("Docs follow the plan in (({}))", o.blocks[4].id),
            None,
            outline::Who::Person,
        )
        .unwrap();
    });
    tx(&rec, |c, l| {
        outline::append(
            c,
            l,
            Some(&vault),
            &plan,
            "Ask Jonas about relay capacity",
            None,
            outline::Who::Agent("claude-code"),
        )
        .unwrap()
    });
    println!("seeded: research {research}, phased {phased}, big {}, broken {}, plan {plan}, checklist {checklist}", big.id, broken.id);
}
