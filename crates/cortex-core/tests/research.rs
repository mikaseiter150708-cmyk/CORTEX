//! Research (02 §7): own record first, the web only through a provider the person switched on (here
//! invented pages that log every request), sentences cited and checked against decisions and dead
//! ends, the privacy rules of §7.3, saving as a note, the Reader hand-over and the page cache. The
//! numbers in the names are the tests of 02 "Tests & Abnahme" they cover.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::assertions_on_result_states,
    clippy::assert_is_empty,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::ids::new_id;
use cortex_core::ledger::Ledger;
use cortex_core::llm::call::Llm;
use cortex_core::recall::ask::AskModel;
use cortex_core::research::web::{FixturePage, FixtureWeb, Offline, WebSearch};
use cortex_core::research::{self, Depth, Request};
use cortex_core::{recall, selection::Selection};
use lessons_common::*;
use serde_json::json;

const CANARY: &str = "zebracorn7781";

fn page(url: &str, title: &str, keywords: &[&str], body: &str) -> FixturePage {
    FixturePage {
        url: url.into(),
        title: title.into(),
        keywords: keywords.iter().map(|k| (*k).to_string()).collect(),
        html: format!(
            "<html><head><title>{title}</title></head><body><article><h1>{title}</h1>{body}</article></body></html>"
        ),
        file: None,
    }
}

fn web() -> FixtureWeb {
    FixtureWeb::new(vec![
        page(
            "https://example.org/desktop",
            "Choosing a desktop framework",
            &["desktop", "framework", "app"],
            "<p>Electron is the best choice for a desktop app today because the whole team knows the web stack.</p>\
             <p>Tauri apps are much smaller and start faster than most alternatives.</p>\
             <p>Many teams ship a desktop framework with an auto updater from day one.</p>",
        ),
        page(
            "https://example.net/sync",
            "Sync engines compared",
            &["sync", "server", "database"],
            "<p>A sync server built on Postgres handles thousands of concurrent writers.</p>\
             <p>SQLite works well for a sync server with a single writer per device.</p>",
        ),
    ])
}

fn corpus(env: &Env) {
    env.talk(
        "desktop",
        None,
        T0,
        &[
            (
                "user",
                "We use Tauri for the desktop app, not Electron, because of the bundle size.",
            ),
            (
                "assistant",
                "Tauri keeps the desktop app small: the bundle is under 10 MB.",
            ),
            (
                "user",
                "The zebracorn7781 launch codes for the desktop app stay private.",
            ),
        ],
        false,
    );
    env.talk(
        "sync",
        None,
        T0 + DAY,
        &[
            (
                "user",
                "Anna Keller thinks the sync server should use SQLite.",
            ),
            (
                "user",
                "The sync server keeps a write-ahead log for every device.",
            ),
        ],
        false,
    );
    let w = env.db.writer();
    // a dead end and a decision of the person
    let rec: String = w
        .query_row(
            "SELECT id FROM records WHERE text LIKE 'We use Tauri%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let dead = format!("dead_{}", &new_id("x")[2..]);
    w.execute(
        "INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by) \
         VALUES (?1, 'Electron for the desktop app', 'Bundle 180 MB, memory 600 MB idle; rejected 2026-03-04.', 1, ?2, ?2, 'test')",
        rusqlite::params![dead, T0],
    )
    .unwrap();
    w.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('dead_end', ?1, ?2, ?3)",
        rusqlite::params![dead, rec, T0],
    )
    .unwrap();
    let dec = new_id("dec");
    w.execute(
        "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, created_at, updated_at, created_by) \
         VALUES (?1, 'Sync database', 'Use SQLite for the sync server.', 'One writer per device; no server to run.', \
                 '[{\"option\":\"Postgres\",\"why_not\":\"a server to run\"}]', ?2, 'global', ?2, ?2, 'test')",
        rusqlite::params![dec, T0],
    )
    .unwrap();
    // Anna is another person the record knows
    w.execute(
        "INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at) \
         VALUES (?1, 'person', 'Anna Keller', 'anna keller', 'test', ?2, ?2)",
        rusqlite::params![new_id("ent"), T0],
    )
    .unwrap();
}

fn engine(env: &Env) -> recall::Env<'static> {
    recall::Env {
        now_ms: env.now(),
        caches: None,
        embedder: None,
        tokens: &Words,
    }
}

fn ask(env: &Env, q: &str, w: Option<&dyn WebSearch>, web_on: bool) -> research::Run {
    let c = env.db.writer();
    research::run(
        &c,
        &engine(env),
        &Request {
            question: q.into(),
            depth: Depth::Quick,
            selection: None,
            web: web_on,
            client: None,
        },
        w,
        None,
        "human",
        env.now(),
    )
    .unwrap()
}

#[test]
fn t28_queries_hold_no_text_of_the_record_and_no_names() {
    let env = bare();
    corpus(&env);
    let w = web();
    let q = "What did Anna Keller say about the sync server database?";
    let pre = research::preview(&env.db.writer(), q, Some(&w), None).unwrap();
    assert_eq!(pre.queries, vec!["say sync server database"]);
    assert!(pre.removed.iter().any(|r| r == "Anna"), "{:?}", pre.removed);
    assert!(pre.web_ready);
    assert_eq!(pre.search.as_deref(), Some("invented web pages (fixtures)"));
    let run = ask(&env, q, Some(&w), true);
    assert!(run.answer.web_used);
    assert_eq!(
        run.answer.sent_queries, pre.queries,
        "exactly what the preview showed"
    );
    // everything the provider received: no record text, no names
    let all = w.requests().join("\n").to_lowercase();
    assert!(!all.is_empty());
    for bad in [CANARY, "anna", "keller", "write-ahead", "tauri"] {
        assert!(!all.contains(bad), "{bad} left the Mac: {all}");
    }
    // a secret in the question is redacted before it could leave
    let pre = research::preview(
        &env.db.writer(),
        "Does sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA work for the sync server?",
        Some(&w),
        None,
    )
    .unwrap();
    assert!(!pre.queries[0].contains("sk-ant"), "{:?}", pre.queries);
    assert!(pre.removed.iter().any(|r| r.starts_with("a secret")));
    // what left is kept with the run, verbatim
    let stored = env.text(
        "SELECT sent_queries FROM research_runs WHERE id = ?1",
        &[&run.id],
    );
    assert_eq!(stored, r#"["say sync server database"]"#);
}

#[test]
fn t29_a_web_sentence_that_recommends_a_dead_end_is_marked() {
    let env = bare();
    corpus(&env);
    let w = web();
    let run = ask(
        &env,
        "Which desktop framework should the app use?",
        Some(&w),
        true,
    );
    let a = &run.answer;
    assert!(!a.own.is_empty(), "own record first");
    assert!(!a.web.is_empty());
    let hit = a
        .sentences
        .iter()
        .find(|s| s.text.starts_with("Electron is the best choice"))
        .expect("the web sentence is in the answer");
    assert_eq!(hit.mark, "contradicts_dead_end");
    let ag = hit.against.as_ref().unwrap();
    assert_eq!(ag.kind, "dead_end");
    assert_eq!(
        ag.reason,
        "Bundle 180 MB, memory 600 MB idle; rejected 2026-03-04."
    );
    // the own sentence that reports the dead end is no contradiction, it is known
    let own = a
        .sentences
        .iter()
        .find(|s| s.text.starts_with("We use Tauri"))
        .unwrap();
    assert_eq!(own.mark, "known");
    assert!(own.text.contains("[own:rec_"));
    // a web sentence only the web has is new, and cited as such
    let tauri = a
        .sentences
        .iter()
        .find(|s| s.text.starts_with("Tauri apps are much smaller"));
    if let Some(t) = tauri {
        assert!(t.text.ends_with("[web:1]"));
    }
    // the rejected option of a decision
    let run = ask(
        &env,
        "Which database for a sync server with many writers?",
        Some(&w),
        true,
    );
    let pg = run
        .answer
        .sentences
        .iter()
        .find(|s| s.text.starts_with("A sync server built on Postgres"))
        .expect("the Postgres sentence");
    assert_eq!(pg.mark, "contradicts_decision");
    assert!(pg
        .against
        .as_ref()
        .unwrap()
        .reason
        .starts_with("You decided against Postgres."));
    let md = research::markdown(&run, "6 December 2026");
    assert!(md.contains("**CONTRADICTS A DECISION**"));
    assert!(md.contains("## What left this Mac"));
}

#[test]
fn t30_offline_shows_only_the_own_record_with_the_exact_line() {
    let env = bare();
    corpus(&env);
    let run = ask(
        &env,
        "Which desktop framework should the app use?",
        Some(&Offline),
        true,
    );
    let a = &run.answer;
    assert_eq!(
        a.notice.as_deref(),
        Some("Web search is offline. Showing what you already know.")
    );
    assert!(a.offline);
    assert!(!a.web_used);
    assert!(a.web.is_empty());
    assert!(!a.own.is_empty());
    assert!(a
        .sentences
        .iter()
        .all(|s| s.cites.iter().all(|c| c.kind == "own")));
    // a failing service: record only, with its code
    let mut failing = web();
    failing.failing = true;
    let run = ask(
        &env,
        "Which desktop framework should the app use?",
        Some(&failing),
        true,
    );
    assert_eq!(run.answer.code.as_deref(), Some(research::CODE_WEB_FAILED));
    assert!(run
        .answer
        .notice
        .unwrap()
        .contains("Showing what you already know"));
    // the way out off: nothing tried, the person told
    let run = ask(
        &env,
        "Which desktop framework should the app use?",
        None,
        true,
    );
    assert_eq!(run.answer.code.as_deref(), Some(research::CODE_WEB_OFF));
    assert!(run.answer.sent_queries.is_empty());
    // nothing own about it
    let run = ask(&env, "How do penguins sleep in winter?", None, false);
    assert!(run.answer.own.is_empty());
    assert!(research::markdown(&run, "x").contains(research::NOTHING_OWN));
}

#[test]
fn the_answer_leads_with_the_records_own_decision() {
    // critic 8A round 2 R1 (D-091): "We decided on Tauri 2" is the record's answer to "which
    // framework"; it leads, ahead of sentences that only share words with the question
    let env = bare();
    env.talk(
        "shell",
        None,
        T0,
        &[
            (
                "user",
                "We tried Electron for the desktop app of Fieldbook first.",
            ),
            (
                "assistant",
                "The Electron build of the Fieldbook desktop app is 180 MB and idles at 600 MB.",
            ),
        ],
        false,
    );
    env.talk(
        "shell-decision",
        None,
        T0 + DAY,
        &[
            (
                "user",
                "We decided on Tauri 2 for the desktop app because the bundle stays under 10 MB.",
            ),
            (
                "assistant",
                "Tauri uses the system web view, so we have to test on the oldest macOS we support.",
            ),
        ],
        false,
    );
    let run = ask(
        &env,
        "Which framework should the desktop app use?",
        None,
        false,
    );
    assert!(run.answer.own.len() >= 2, "{:?}", run.answer.own);
    let first = run.answer.sentences.first().expect("an answer line");
    assert!(
        first.text.starts_with("We decided on Tauri 2"),
        "{:?} / own {:?}",
        run.answer.sentences,
        run.answer.own
    );
    // the decision table counts too: its evidence entry leads without the words "we decided"
    let env = bare();
    corpus(&env);
    let w = env.db.writer();
    let rec: String = w
        .query_row(
            "SELECT id FROM records WHERE text LIKE 'Anna Keller thinks%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let dec: String = w
        .query_row("SELECT id FROM decisions LIMIT 1", [], |r| r.get(0))
        .unwrap();
    w.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('decision', ?1, ?2, ?3)",
        rusqlite::params![dec, rec, T0],
    )
    .unwrap();
    drop(w);
    let run = ask(&env, "What should the sync server use?", None, false);
    assert!(
        run.answer.sentences[0]
            .text
            .starts_with("Anna Keller thinks the sync server should use SQLite"),
        "{:?}",
        run.answer.sentences
    );
    assert!(research::states_decision(
        "Decision: batch the replay in steps of 500."
    ));
    assert!(!research::states_decision(
        "The relay forwards encrypted batches."
    ));
}

#[test]
fn the_decision_on_the_question_is_an_own_passage_even_when_the_recall_misses_it() {
    // critic 8A R1, round 3: in the big demo record the recall returned only the decision's note
    // line ("decided — Desktop framework", no source entry), so the answer never quoted the decision.
    // The evidence entry of an active decision whose title the question names is always read.
    let env = bare();
    env.talk(
        "shell-decision",
        None,
        T0,
        &[("user", "Tauri 2 it is, for the desktop app of Fieldbook.")],
        false,
    );
    env.talk(
        "pricing",
        None,
        T0 + DAY,
        &[(
            "user",
            "We decided on two pricing tiers for the field teams.",
        )],
        false,
    );
    let w = env.db.writer();
    let rec: String = w
        .query_row(
            "SELECT id FROM records WHERE text LIKE 'Tauri 2 it is%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    for (title, decision, ev) in [
        (
            "Desktop framework",
            "Use Tauri 2 for the desktop app.",
            rec.clone(),
        ),
        ("Pricing tiers", "Two tiers.", rec.clone()),
    ] {
        let id = new_id("dec");
        w.execute(
            "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?3, '', '[]', ?4, 'global', ?4, ?4, 'user')",
            rusqlite::params![id, title, decision, T0],
        )
        .unwrap();
        if title == "Desktop framework" {
            w.execute(
                "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('decision', ?1, ?2, ?3)",
                rusqlite::params![id, ev, T0],
            )
            .unwrap();
        }
    }
    // the title is named by the question: its evidence entry; another question: none
    assert_eq!(
        research::decisions_on(&w, "Which desktop framework should Fieldbook use?").unwrap(),
        vec![rec.clone()]
    );
    assert!(research::decisions_on(&w, "What did the field test show?")
        .unwrap()
        .is_empty());
    // a decision without an evidence entry adds nothing
    assert!(research::decisions_on(&w, "Which pricing tiers?")
        .unwrap()
        .is_empty());
    drop(w);
    let run = ask(
        &env,
        "Which desktop framework should Fieldbook use?",
        None,
        false,
    );
    let first = run.answer.sentences.first().expect("an answer line");
    assert!(
        first.text.starts_with("Tauri 2 it is"),
        "{:?} / own {:?}",
        run.answer.sentences,
        run.answer.own
    );
}

#[test]
fn only_my_record_sends_nothing_and_a_selection_narrows_it() {
    let env = bare();
    corpus(&env);
    let w = web();
    let run = ask(
        &env,
        "Which desktop framework should the app use?",
        Some(&w),
        false,
    );
    assert!(w.requests().is_empty(), "Only my record: no request at all");
    assert!(run.answer.sent_queries.is_empty());
    let c = env.db.writer();
    let run = research::run(
        &c,
        &engine(&env),
        &Request {
            question: "What does the sync server keep?".into(),
            depth: Depth::Deep,
            selection: Some(Selection::Search {
                query: "write-ahead".into(),
                filters: None,
            }),
            web: false,
            client: None,
        },
        None,
        None,
        "machine",
        env.now(),
    )
    .unwrap();
    assert_eq!(run.answer.own.len(), 1);
    assert!(run.answer.own[0].quote.contains("write-ahead log"));
    assert_eq!(run.answer.depth, "deep");
}

#[test]
fn saving_as_a_note_the_reader_hand_over_and_the_30_day_cache() {
    let env = bare();
    corpus(&env);
    let w = web();
    let run = ask(
        &env,
        "Which desktop framework should the app use?",
        Some(&w),
        true,
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM research_web_sources WHERE run_id = ?1 AND text IS NOT NULL",
            &[&run.id]
        ),
        i64::try_from(run.answer.web.len()).unwrap()
    );
    let mut c = env.db.writer();
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let note = research::save_note(&tx, &l, &run.id, env.now()).unwrap();
    let item = research::to_reader(&tx, &l, &run.id, 1, env.now()).unwrap();
    drop(l);
    tx.commit().unwrap();
    drop(c);
    assert_eq!(
        env.text("SELECT created_by FROM notes WHERE id = ?1", &[&note]),
        "ai"
    );
    assert_eq!(
        env.text("SELECT origin FROM notes WHERE id = ?1", &[&note]),
        "generated"
    );
    let body = env.text("SELECT body_md FROM notes WHERE id = ?1", &[&note]);
    assert!(body.contains("## From the web"));
    assert!(body.contains("https://example.org/desktop"));
    assert!(
        env.num(
            "SELECT count(*) FROM provenance WHERE object_type = 'note' AND object_id = ?1",
            &[&note]
        ) >= 1
    );
    assert_eq!(
        env.text(
            "SELECT author FROM ledger_entries WHERE object_id = ?1",
            &[&note]
        ),
        "machine"
    );
    assert_eq!(
        research::get(&env.db.writer(), &run.id)
            .unwrap()
            .note_id
            .as_deref(),
        Some(note.as_str())
    );
    // the page in the Reader: paragraphs as quoted records
    assert!(env.num(
        "SELECT count(*) FROM records r JOIN reader_items i ON i.conversation_id = r.conversation_id WHERE i.entity_id = ?1 AND r.author = 'quoted'",
        &[&item]
    ) >= 2);
    // 31 days later the cache goes, except the page taken into the Reader
    let n = research::purge_cache(&env.db.writer(), env.now() + 31 * DAY).unwrap();
    assert_eq!(n, run.answer.web.len() - 1);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM research_web_sources WHERE run_id = ?1 AND text IS NOT NULL",
            &[&run.id]
        ),
        1
    );
    let listed = research::list(&env.db.writer(), 10).unwrap();
    assert_eq!(listed[0]["id"], json!(run.id));
    env.verify_ok();
}

#[test]
fn with_a_model_own_entries_of_closed_spaces_stay_local_and_uncited_lines_go() {
    let env = bare();
    corpus(&env);
    let desktop: String = env.text(
        "SELECT conversation_id FROM records WHERE text LIKE 'We use Tauri%'",
        &[],
    );
    env.open_space(&desktop, "Private", "local_only");
    let (provider, _acc) = env.api();
    provider.push_text(
        &json!({"groups": [{"key": "answer", "statements": [
            {"text": "Electron is the best choice for a desktop app today.", "cites": [1]},
            {"text": "Tauri apps are smaller.", "cites": [2]},
            {"text": "Something nobody said.", "cites": []}
        ]}]})
        .to_string(),
        200,
        60,
    );
    let c = env.db.writer();
    let l = Llm {
        conn: &c,
        clock: &env.clock,
        tok: &Words,
        sleeper: &env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let w = web();
    let run = research::run(
        &c,
        &engine(&env),
        &Request {
            question: "Which desktop framework should the app use?".into(),
            depth: Depth::Quick,
            selection: None,
            web: true,
            client: None,
        },
        Some(&w),
        Some(AskModel { llm: &l, route }),
        "human",
        env.now(),
    )
    .unwrap();
    let a = &run.answer;
    assert_eq!(a.mode, "generative", "{a:?}");
    assert_eq!(a.dropped, 1);
    let seen = provider.seen_text();
    assert!(seen.contains("WEB"));
    assert!(
        !seen.contains("We use Tauri"),
        "an entry of a local-only space never goes to a cloud model"
    );
    assert!(!seen.contains(CANARY));
    assert!(a.local_only >= 1, "{a:?}");
    assert!(a
        .notice
        .as_deref()
        .unwrap()
        .ends_with("of your entries were used only locally"));
    assert!(a.sentences.iter().all(|s| !s.cites.is_empty()));
    // the model's web sentence still meets the dead end
    assert_eq!(a.sentences[0].mark, "contradicts_dead_end");
}

/// D-100, critic 8A round 3 H2: a saved Research note is not "your record" the next time, and no
/// raw id stands in the note or in an answer.
#[test]
fn a_saved_research_note_is_not_quoted_back_and_shows_no_raw_id() {
    let env = bare();
    corpus(&env);
    let q = "Which desktop framework should the app use?";
    let run = ask(&env, q, None, false);
    let mut c = env.db.writer();
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let note = research::save_note(&tx, &l, &run.id, env.now()).unwrap();
    drop(l);
    tx.commit().unwrap();
    drop(c);
    let body = env.text("SELECT body_md FROM notes WHERE id = ?1", &[&note]);
    assert!(!body.contains("rec_") && !body.contains('`'), "{body}");
    let again = ask(&env, q, None, false);
    assert!(!again.answer.own.is_empty());
    for o in &again.answer.own {
        assert_ne!(o.id, note, "the saved note came back as an own source");
        assert!(!o.label.starts_with("Research:"), "{}", o.label);
        assert!(!o.quote.contains("rec_"), "{}", o.quote);
    }
    for s in &again.answer.sentences {
        assert!(
            !research::strip_cites(&s.text).contains("rec_"),
            "{}",
            s.text
        );
    }
}

/// D-100, critic 8A round 3 H3: the critic's own sentences against the seed's decisions. A sentence
/// that states or supports a decision is no contradiction; one that recommends the rejected option
/// or negates the decision still is.
#[test]
fn supporting_sentences_are_not_marked_as_contradicting() {
    let env = bare();
    let w = env.db.writer();
    for (title, decision, alts) in [
        (
            "Sync database",
            "Use SQLite on each device; the sync server only relays encrypted changes.",
            r#"[{"option":"Postgres","why_not":"a second database on the server"}]"#,
        ),
        (
            "Desktop framework",
            "Use Tauri 2 for the desktop app, not Electron.",
            r#"[{"option":"Electron","why_not":"180 MB bundle, 600 MB idle"}]"#,
        ),
    ] {
        w.execute(
            "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?3, 'reasons', ?4, ?5, 'global', ?5, ?5, 'test')",
            rusqlite::params![new_id("dec"), title, decision, alts, T0],
        )
        .unwrap();
    }
    w.execute(
        "INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by) \
         VALUES (?2, 'Electron for the desktop app', '180 MB bundle', 1, ?1, ?1, 'test')",
        rusqlite::params![T0, format!("dead_{}", &new_id("x")[2..])],
    )
    .unwrap();
    let no = [
        "We decided on Tauri 2 for the desktop app because the bundle stays under 10 MB.",
        "With SQLite on the device, a sync server built on Postgres would only add a second database to run.",
        "a sync server only relays encrypted changes between your devices, it never needs to read them",
        "Then the device database is the truth and the sync server only relays changes between devices.",
        "Electron for the desktop app is a dead end for us: the laptops in the field are old.",
    ];
    for s in no {
        let got = research::contradiction(&w, s, &[]).unwrap();
        assert!(got.is_none(), "{s} → {got:?}");
    }
    let yes = [
        (
            "Electron is the best choice for a desktop app today because the whole team already knows the web stack.",
            "dead_end",
        ),
        ("Use Postgres for the sync server.", "decision"),
        (
            "Do not use SQLite on each device, the sync server only relays encrypted changes.",
            "decision",
        ),
    ];
    for (s, kind) in yes {
        let got = research::contradiction(&w, s, &[]).unwrap();
        assert_eq!(got.map(|a| a.kind).as_deref(), Some(kind), "{s}");
    }
}
