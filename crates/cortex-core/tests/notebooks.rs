//! Notebooks (spec 15 Part B) on a small invented corpus: sources as a view on the record, the chat
//! that answers only from activated sources (No AI and a scripted model), the studio outputs, card
//! suggestions, quiz grading and the export folder. The numbers in the names are the tests of
//! spec 15 "Tests & Abnahme" they cover.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::ids::new_id;
use cortex_core::llm::call::Llm;
use cortex_core::notebooks::{self, chat, export, studio, text::Footnote};
use cortex_core::recall::ask::AskModel;
use lessons_common::*;
use serde_json::{json, Value};

struct Corpus {
    env: Env,
    nb: String,
    sync: String,
    cells: String,
    note: String,
    lesson: String,
    secret: String,
    budget: String,
    first_sync_record: String,
}

fn conv_of(env: &Env, name: &str) -> String {
    env.text(
        "SELECT id FROM conversations WHERE conv_key LIKE ?1",
        &[&format!("%:{name}")],
    )
}

/// Four sources in a notebook, one more switched off, and a conversation outside the notebook.
fn corpus() -> Corpus {
    let env = bare();
    env.talk(
        "sync",
        None,
        T0,
        &[
            (
                "user",
                "We will use Postgres for the sync server because it scales.",
            ),
            (
                "assistant",
                "Postgres handles many writers on the sync server well.",
            ),
            (
                "user",
                "How much does the hosting of the sync server cost per month?",
            ),
            (
                "user",
                "The sync server keeps a write-ahead log for every device.",
            ),
        ],
        false,
    );
    env.talk(
        "cells",
        None,
        T0 + 70 * DAY,
        &[
            ("user", "The mitochondria is the powerhouse of the cell."),
            (
                "assistant",
                "Spaced repetition helps you remember cell biology terms.",
            ),
            (
                "user",
                "Spaced repetition works best with short daily reviews.",
            ),
            ("user", "What is spaced repetition?"),
            (
                "assistant",
                "Spaced repetition means reviewing a card just before you would forget it.",
            ),
        ],
        false,
    );
    env.talk(
        "secret",
        None,
        T0 + 71 * DAY,
        &[(
            "user",
            "The zebracorn launch plan for the sync server is ready.",
        )],
        false,
    );
    env.talk(
        "budget",
        None,
        T0 + 72 * DAY,
        &[(
            "user",
            "The quokka budget for the sync server is 9000 francs.",
        )],
        false,
    );
    let note = new_id("note");
    env.exec(
        "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by) \
         VALUES (?1, 'Sync decision', 'sync-decision', ?2, 'human', ?3, ?3, 'test')",
        rusqlite::params![
            note,
            "# Sync decision\nWe will not use Postgres for the sync server; SQLite is enough.\nThe sync server stores 400 devices.",
            T0 + 30 * DAY
        ],
    );
    let lesson = new_id("les");
    env.exec(
        "INSERT INTO lessons(id, title, rule, mistake, severity, confidence, created_at, updated_at, created_by) \
         VALUES (?1, 'Ask before long renders', 'Ask before starting a long render.', 'Started a two hour render without asking.', 'high', 0.9, ?2, ?2, 'test')",
        rusqlite::params![lesson, T0 + 10 * DAY],
    );
    let sync = conv_of(&env, "sync");
    let cells = conv_of(&env, "cells");
    let secret = conv_of(&env, "secret");
    let budget = conv_of(&env, "budget");
    let first_sync_record = env.text(
        "SELECT id FROM records WHERE conversation_id = ?1 ORDER BY position LIMIT 1",
        &[&sync],
    );
    let w = env.db.writer();
    let nb = notebooks::create(&w, "Sync and study", Some("A test notebook"), T0).unwrap();
    for (ty, id) in [
        (None, sync.as_str()),
        (None, cells.as_str()),
        (Some("note"), note.as_str()),
        (None, lesson.as_str()),
        (None, budget.as_str()),
    ] {
        notebooks::add_source(&w, &nb.id, ty, id, T0).unwrap();
    }
    notebooks::set_enabled(&w, &nb.id, &budget, false, T0).unwrap();
    drop(w);
    Corpus {
        env,
        nb: nb.id,
        sync,
        cells,
        note,
        lesson,
        secret,
        budget,
        first_sync_record,
    }
}

impl Corpus {
    /// A number read through a reader: the tests hold the writer while they look.
    fn num(&self, sql: &str) -> i64 {
        self.env
            .db
            .reader()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    fn text(&self, sql: &str, id: &str) -> String {
        self.env
            .db
            .reader()
            .unwrap()
            .query_row(sql, [id], |r| r.get(0))
            .unwrap()
    }
    fn ask(&self, q: &str) -> chat::ChatAnswer {
        let r = self.env.db.reader().unwrap();
        chat::chat(&r, &self.nb, q, &[], None).unwrap()
    }
    /// The text of the unit a footnote points at.
    fn unit_text(&self, f: &Footnote) -> String {
        match f.unit_type.as_str() {
            "record" => self.text("SELECT text FROM records WHERE id = ?1", &f.unit_id),
            "note" => self.text("SELECT body_md FROM notes WHERE id = ?1", &f.unit_id),
            _ => self.text(
                "SELECT trim(rule) || char(10) || trim(mistake) FROM lessons WHERE id = ?1",
                &f.unit_id,
            ),
        }
    }
    /// Every footnote quotes its unit verbatim at the place it names, and comes from an activated
    /// source of the notebook.
    fn check_footnotes(&self, list: &[Footnote]) {
        let on = [&self.sync, &self.cells, &self.note, &self.lesson];
        for f in list {
            let text = self.unit_text(f);
            let at: String = text
                .chars()
                .skip(f.start_char)
                .take(f.end_char - f.start_char)
                .collect();
            assert_eq!(at, f.quote, "footnote {} is verbatim at its place", f.n);
            assert!(
                on.contains(&&f.source_id),
                "{} is an activated source",
                f.source_id
            );
        }
    }
}

fn markers(answer: &str) -> Vec<usize> {
    let re = regex::Regex::new(r"\[(\d+)\]").unwrap();
    re.captures_iter(answer)
        .map(|c| c[1].parse().unwrap())
        .collect()
}

#[test]
fn sources_are_a_view_on_the_record() {
    let c = corpus();
    let r = c.env.db.reader().unwrap();
    let nb = notebooks::get(&r, &c.nb).unwrap();
    assert_eq!(nb.sources.len(), 5);
    let labels: Vec<(&str, &str, u32, bool)> = nb
        .sources
        .iter()
        .map(|s| (s.source_type.as_str(), s.label.as_str(), s.units, s.enabled))
        .collect();
    assert!(
        labels.contains(&("conversation", "sync", 4, true)),
        "{labels:?}"
    );
    assert!(labels.contains(&("note", "Sync decision", 1, true)));
    assert!(labels.contains(&("lesson", "Ask before long renders", 1, true)));
    assert!(labels.contains(&("conversation", "budget", 1, false)));
    // nothing is copied: the notebook tables hold pointers only
    let texts = c.num("SELECT count(*) FROM notebook_sources WHERE source_id LIKE '%Postgres%'");
    assert_eq!(texts, 0);
    drop(r);
    let w = c.env.db.writer();
    // wrong ids are refused, adding twice keeps one row, a record works as a source too
    assert!(notebooks::add_source(&w, &c.nb, None, "planet_1", T0).is_err());
    assert!(notebooks::add_source(&w, &c.nb, Some("web"), "https://example.org", T0).is_err());
    assert!(notebooks::add_source(&w, &c.nb, Some("note"), &c.sync, T0).is_err());
    assert!(notebooks::add_source(&w, &c.nb, None, "rec_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", T0).is_err());
    notebooks::add_source(&w, &c.nb, None, &c.sync, T0).unwrap();
    let nb = notebooks::add_source(&w, &c.nb, None, &c.first_sync_record, T0).unwrap();
    assert_eq!(nb.sources.len(), 6);
    // the entry is reached twice (record and conversation) but read once
    let mask = notebooks::mask(&w, cortex_core::recall::Destination::Ui).unwrap();
    let ps = notebooks::passages(&w, &c.nb, &mask).unwrap();
    let n = ps
        .iter()
        .filter(|p| p.unit_id == c.first_sync_record)
        .count();
    assert_eq!(n, 1);
    // rename, list, remove, delete
    notebooks::update(&w, &c.nb, Some("  Sync  notebook "), Some(None), T0 + 1).unwrap();
    let l = notebooks::list(&w).unwrap();
    assert_eq!(l[0].title, "Sync notebook");
    assert_eq!(l[0].sources, 6);
    assert_eq!(l[0].enabled, 5);
    assert!(l[0].description.is_none());
    notebooks::remove_source(&w, &c.nb, &c.first_sync_record, T0 + 2).unwrap();
    notebooks::delete(&w, &c.nb).unwrap();
    assert!(notebooks::get(&w, &c.nb).is_err());
    assert_eq!(c.num("SELECT count(*) FROM notebook_sources"), 0);
    // the record keeps everything
    assert_eq!(
        c.num("SELECT count(*) FROM records WHERE text LIKE '%Postgres%'"),
        2
    );
}

#[test]
fn t18_chat_answers_only_from_activated_sources() {
    let c = corpus();
    let a = c.ask("Which database for the sync server?");
    assert!(a.found, "{}", a.answer);
    assert_eq!(a.mode, "extractive");
    assert!(a.answer.contains("Postgres"), "{}", a.answer);
    c.check_footnotes(&a.footnotes);
    // every marker has its footnote and every footnote is used
    let ms = markers(&a.answer);
    assert!(!ms.is_empty());
    for f in &a.footnotes {
        assert!(ms.contains(&f.n));
    }
    // the outside conversation and the switched-off one never appear, whatever is asked
    for q in [
        "zebracorn launch plan",
        "quokka budget sync server",
        "What is the budget of the sync server in francs?",
    ] {
        let a = c.ask(q);
        assert!(!a.answer.contains("zebracorn"), "{q}: {}", a.answer);
        assert!(!a.answer.contains("quokka"), "{q}: {}", a.answer);
        assert!(
            a.footnotes
                .iter()
                .all(|f| f.source_id != c.secret && f.source_id != c.budget),
            "{q}"
        );
    }
    // not answered: said plainly
    let a = c.ask("quokka budget");
    assert!(!a.found);
    assert!(a
        .answer
        .starts_with("The sources in this notebook don't answer this."));
    // switch the budget on: now it answers from it; off again: no longer cited
    let w = c.env.db.writer();
    notebooks::set_enabled(&w, &c.nb, &c.budget, true, T0).unwrap();
    drop(w);
    let a = c.ask("quokka budget");
    assert!(a.found, "{}", a.answer);
    assert!(a.footnotes.iter().any(|f| f.source_id == c.budget));
    let w = c.env.db.writer();
    notebooks::set_enabled(&w, &c.nb, &c.budget, false, T0).unwrap();
    drop(w);
    let a = c.ask("quokka budget");
    assert!(!a.found);
    assert!(a.footnotes.iter().all(|f| f.source_id != c.budget));
    // switch everything off: the chat says so
    let w = c.env.db.writer();
    notebooks::set_all(&w, &c.nb, false, T0).unwrap();
    drop(w);
    let a = c.ask("Postgres sync server");
    assert!(!a.found);
    assert!(a.footnotes.is_empty());
    // a hidden entry is gone even from an activated source
    let w = c.env.db.writer();
    notebooks::set_all(&w, &c.nb, true, T0).unwrap();
    w.execute(
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE conversation_id = ?1",
        [&c.budget],
    )
    .unwrap();
    drop(w);
    let a = c.ask("quokka budget");
    assert!(!a.found, "{}", a.answer);
}

#[test]
fn chat_answers_notes_lessons_and_german() {
    let c = corpus();
    let a = c.ask("How many devices does the sync server store?");
    assert!(a.found);
    assert!(
        a.footnotes.iter().any(|f| f.unit_id == c.note),
        "{:?}",
        a.footnotes
    );
    assert!(a.answer.contains("Your note"));
    c.check_footnotes(&a.footnotes);
    let a = c.ask("long render");
    assert!(a.found);
    assert!(a.footnotes.iter().any(|f| f.unit_id == c.lesson));
    c.check_footnotes(&a.footnotes);
    let a = c.ask("Was kostet das Hosting pro Monat?");
    assert!(!a.suggested.is_empty());
    // questions in the sources count half: a statement wins when there is one
    let a = c.ask("write-ahead log device");
    assert!(a.answer.contains("keeps a write-ahead log"));
}

#[test]
fn chat_with_a_scripted_model_sees_only_activated_sources() {
    let c = corpus();
    // the sources must be readable by a cloud model: put them into a space with ai_access = all
    for conv in [&c.sync, &c.cells, &c.secret, &c.budget] {
        c.env.open_space(conv, "Work", "all");
    }
    let (provider, _account) = c.env.api();
    provider.push_text(
        &json!({"answer": "You planned Postgres for the sync server [1], but your note says SQLite is enough [2]. A wrong one [9]."}).to_string(),
        100,
        30,
    );
    let w = c.env.db.writer();
    let llm = Llm {
        conn: &w,
        clock: &c.env.clock,
        tok: &Words,
        sleeper: &c.env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let a = chat::chat(
        &w,
        &c.nb,
        "Which database for the sync server, Postgres or SQLite?",
        &[],
        Some(AskModel { llm: &llm, route }),
    )
    .unwrap();
    assert_eq!(a.mode, "generative", "{:?}", a.refused);
    assert_eq!(a.removed_markers, 1);
    assert!(a.found);
    let seen = provider.seen_text();
    assert!(seen.contains("You answer questions inside one CORTEX notebook."));
    assert!(seen.contains("Postgres"));
    assert!(!seen.contains("zebracorn"), "outside the notebook");
    assert!(!seen.contains("quokka"), "switched off");
    // markers became footnotes on verbatim sentences
    let ms = markers(&a.answer);
    assert_eq!(ms.len(), a.footnotes.len());
    drop(w);
    c.check_footnotes(&a.footnotes);
}

/// The notebook's chat on the built-in model gets the product Ask's built-in adaptation (D-075,
/// `recall::ask::call_shape_for`): the one-or-two-sentence rule in the task and the answer's length
/// capped in the schema (the grammar), so it cannot retell the material until the token limit. A
/// cloud model gets the plain call.
#[test]
fn chat_on_the_builtin_model_gets_the_asks_builtin_shape() {
    use cortex_core::llm::provider::FakeProvider;
    use cortex_core::recall::ask;
    let c = corpus();
    for conv in [&c.sync, &c.cells, &c.secret, &c.budget] {
        c.env.open_space(conv, "Work", "local_only");
    }
    c.env.set("memory.mode", &json!("local"));
    {
        let w = c.env.db.writer();
        cortex_core::llm::builtin::ensure_account(&w, 0).unwrap();
    }
    let provider = FakeProvider::local(cortex_core::llm::builtin::NAME, "qwen-test");
    provider.push_text(
        &json!({"answer": "Your note says SQLite is enough for the sync server [1]."}).to_string(),
        100,
        20,
    );
    let w = c.env.db.writer();
    let llm = Llm {
        conn: &w,
        clock: &c.env.clock,
        tok: &Words,
        sleeper: &c.env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: true,
    };
    let q = "Which database for the sync server, Postgres or SQLite?";
    let a = chat::chat(&w, &c.nb, q, &[], Some(AskModel { llm: &llm, route })).unwrap();
    assert_eq!(a.mode, "generative", "{:?}", a.refused);
    let seen = provider.seen();
    assert_eq!(seen.len(), 1);
    let req = &seen[0].request;
    let shape = ask::call_shape_for(
        "the notebook's material",
        q,
        cortex_core::llm::builtin::NAME,
    );
    assert_eq!(req.schema.as_ref(), Some(&shape.schema));
    assert_eq!(
        shape.schema["properties"]["answer"]["maxLength"],
        json!(ask::BUILTIN_MAX_CHARS)
    );
    assert_eq!(req.max_tokens, shape.max_tokens);
    assert!(req.outgoing_text().contains(ask::BUILTIN_RULE));
    assert!(req.outgoing_text().contains(&shape.task));
    // a cloud model's call stays the plain one
    let api = ask::call_shape_for("the notebook's material", q, "anthropic");
    assert!(!api.task.contains(ask::BUILTIN_RULE));
    assert_eq!(api.schema, ask::schema());
}

#[test]
fn chat_falls_back_without_a_model_answer() {
    let c = corpus();
    let (provider, _account) = c.env.api();
    // the record is unsorted (local only): a cloud model gets nothing, the No-AI answer stands
    let w = c.env.db.writer();
    let llm = Llm {
        conn: &w,
        clock: &c.env.clock,
        tok: &Words,
        sleeper: &c.env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let a = chat::chat(
        &w,
        &c.nb,
        "Postgres sync server",
        &[],
        Some(AskModel { llm: &llm, route }),
    )
    .unwrap();
    assert_eq!(a.mode, "extractive");
    assert!(a.refused.is_some());
    assert_eq!(provider.calls(), 0);
    assert!(a.found);
}

#[test]
fn source_guide_and_text_outputs_quote_their_sources() {
    let c = corpus();
    let w = c.env.db.writer();
    let g = studio::source_guides(&w, &c.nb).unwrap();
    assert_eq!(g.guides.len(), 5);
    let sync = g.guides.iter().find(|x| x.id == c.sync).unwrap();
    assert!(!sync.summary.is_empty());
    assert!(
        sync.topics
            .iter()
            .any(|t| t.to_lowercase().contains("sync server")),
        "{:?}",
        sync.topics
    );
    assert!(!sync.questions.is_empty());
    let off = g.guides.iter().find(|x| x.id == c.budget).unwrap();
    assert!(
        !off.enabled && off.summary.is_empty(),
        "a switched-off source is not read"
    );
    c.check_footnotes(&g.footnotes);
    for kind in [
        "study_guide",
        "faq",
        "timeline",
        "briefing",
        "gaps",
        "mindmap",
        "slides",
    ] {
        let o = studio::generate(&w, &c.nb, kind, &Value::Null, T0).unwrap();
        let fns: Vec<Footnote> = serde_json::from_value(o.body["footnotes"].clone()).unwrap();
        assert!(!fns.is_empty(), "{kind} has footnotes");
        c.check_footnotes(&fns);
        // every ref points at a footnote
        for r in studio::all_refs(&o.body) {
            assert!(fns.iter().any(|f| f.n == r), "{kind}: ref {r}");
        }
        let s = o.body.to_string();
        assert!(!s.contains("zebracorn") && !s.contains("quokka"), "{kind}");
    }
    // the FAQ pairs the question asked in the sources with the reply that followed
    let o = studio::generate(&w, &c.nb, "faq", &Value::Null, T0).unwrap();
    let asked = &o.body["sections"][0];
    assert_eq!(asked["heading"], "Asked in your sources");
    assert!(asked["items"][0]["label"]
        .as_str()
        .unwrap()
        .starts_with("What is spaced repetition?"));
    assert!(asked["items"][0]["text"]
        .as_str()
        .unwrap()
        .contains("just before you would forget"));
    // the timeline runs in time order
    let o = studio::generate(&w, &c.nb, "timeline", &Value::Null, T0).unwrap();
    let months: Vec<&str> = o.body["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["heading"].as_str().unwrap())
        .collect();
    assert_eq!(months.first(), Some(&"December 2026"));
    assert!(months.len() >= 2);
    // a date the record cannot prove says so in the same words as the rest of Notebooks and Studio
    // ("date not proven", never "claimed": agent S, round 3)
    let labels: Vec<String> = o.body["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["items"].as_array().unwrap().iter())
        .filter_map(|i| i["label"].as_str().map(str::to_string))
        .collect();
    assert!(!labels.is_empty());
    assert!(labels.iter().all(|l| !l.contains("claimed")), "{labels:?}");
    // the outputs are saved and listed
    let nb = notebooks::get(&w, &c.nb).unwrap();
    assert_eq!(nb.outputs.len(), 9);
    assert!(nb.outputs.iter().any(|o| o.kind == "guide"));
    assert!(studio::generate(&w, &c.nb, "poem", &Value::Null, T0).is_err());
}

#[test]
fn t20_compare_shows_contradictions_with_quotes_from_both() {
    let c = corpus();
    let w = c.env.db.writer();
    let o = studio::generate(&w, &c.nb, "compare", &json!({"a": c.sync, "b": c.note}), T0).unwrap();
    let contra = o.body["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["heading"] == "Contradictions")
        .expect("a contradiction section");
    let it = &contra["items"][0];
    let refs: Vec<usize> = serde_json::from_value(it["refs"].clone()).unwrap();
    assert_eq!(refs.len(), 2);
    let fns: Vec<Footnote> = serde_json::from_value(o.body["footnotes"].clone()).unwrap();
    let fa = fns.iter().find(|f| f.n == refs[0]).unwrap();
    let fb = fns.iter().find(|f| f.n == refs[1]).unwrap();
    assert_eq!(fa.source_id, c.sync);
    assert_eq!(fb.source_id, c.note);
    assert!(fa.quote.contains("We will use Postgres"));
    assert!(fb.quote.contains("We will not use Postgres"));
    let text = it["text"].as_str().unwrap();
    assert!(text.contains(&fa.quote) && text.contains(&fb.quote));
    drop(w);
    c.check_footnotes(&fns);
    let w = c.env.db.writer();
    // two activated sources are needed
    assert!(studio::generate(
        &w,
        &c.nb,
        "compare",
        &json!({"a": c.sync, "b": c.budget}),
        T0
    )
    .is_err());
    assert!(
        studio::generate(&w, &c.nb, "compare", &json!({"a": c.sync, "b": c.sync}), T0).is_err()
    );
}

#[test]
fn t21_what_is_missing_offers_research_only_with_consent() {
    let c = corpus();
    let w = c.env.db.writer();
    let o = studio::generate(&w, &c.nb, "gaps", &Value::Null, T0).unwrap();
    let open = &o.body["sections"][0];
    assert_eq!(open["heading"], "Questions your sources leave open");
    assert!(open.to_string().contains("How much does the hosting"));
    assert!(
        !open.to_string().contains("What is spaced repetition?"),
        "that one is answered"
    );
    let time = o.body["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["heading"] == "Gaps in time")
        .unwrap();
    assert!(time.to_string().contains("Nothing between"));
    let cover = o.body["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["heading"] == "Coverage")
        .unwrap();
    assert!(cover.to_string().contains("1 source is switched off"));
    let research = o.body["research"].as_array().unwrap();
    assert!(!research.is_empty());
    assert!(research.iter().all(|r| r["needs_consent"] == true));
    // without a yes nothing starts; with a yes nothing leaves either (research is not built)
    assert!(studio::research(false, "How much?").is_err());
    let r = studio::research(true, "How much?").unwrap();
    assert_eq!(r["started"], false);
    assert_eq!(r["sent"], 0);
    assert_eq!(c.num("SELECT count(*) FROM egress_log"), 0);
}

#[test]
fn t22_mindmap_nodes_ask_a_question() {
    let c = corpus();
    let w = c.env.db.writer();
    let o = studio::generate(&w, &c.nb, "mindmap", &Value::Null, T0).unwrap();
    let m: studio::MindMap = serde_json::from_value(o.body).unwrap();
    assert_eq!(m.root.label, "Sync and study");
    assert!(
        (3..=9).contains(&m.root.children.len()),
        "{}",
        m.root.children.len()
    );
    assert!(m.nodes <= 150);
    let branch = &m.root.children[0];
    assert!(branch.question.starts_with("What do my sources say about"));
    assert!(!branch.refs.is_empty());
    drop(w);
    // the question of a node is a chat question the notebook answers
    let a = c.ask(&branch.question);
    assert!(a.found, "{}: {}", branch.question, a.answer);
    c.check_footnotes(&a.footnotes);
}

#[test]
fn t19_audio_script_has_a_source_for_every_statement() {
    let c = corpus();
    let w = c.env.db.writer();
    for (minutes, tone, lang) in [
        (3, "factual", "en"),
        (8, "critical", "en"),
        (15, "casual", "de"),
    ] {
        let o = studio::generate(
            &w,
            &c.nb,
            "audio",
            &json!({"minutes": minutes, "tone": tone, "language": lang}),
            T0,
        )
        .unwrap();
        let s: studio::Script = serde_json::from_value(o.body.clone()).unwrap();
        assert_eq!(s.target_words, minutes * 150);
        assert_eq!(s.voice.calls_made, 0);
        assert_eq!(s.voice.engine, "none");
        assert!(
            s.lines.iter().any(|l| l.voice == "VOICE_A")
                && s.lines.iter().any(|l| l.voice == "VOICE_B")
        );
        let statements: Vec<_> = s.lines.iter().filter(|l| l.statement).collect();
        assert!(!statements.is_empty());
        for l in &statements {
            assert!(!l.refs.is_empty());
            for r in &l.refs {
                let f = s.footnotes.iter().find(|f| f.n == *r).unwrap();
                assert!(l.text.contains(&f.quote), "the line says the quoted words");
            }
        }
        // moderation lines claim nothing from the sources
        assert!(s
            .lines
            .iter()
            .filter(|l| !l.statement)
            .all(|l| l.refs.is_empty()));
        // the corpus is small: the script says it is short instead of padding
        assert!(s.short);
        assert!(s.words < s.target_words);
        c.check_footnotes(&s.footnotes);
    }
    // options are checked
    assert!(studio::generate(&w, &c.nb, "audio", &json!({"minutes": 5}), T0).is_err());
    assert!(studio::generate(&w, &c.nb, "audio", &json!({"tone": "angry"}), T0).is_err());
    // interrupt and ask: a chat turn over the script, at the line it stopped
    let o = studio::generate(&w, &c.nb, "audio", &json!({}), T0).unwrap();
    let s: studio::Script = serde_json::from_value(o.body).unwrap();
    let line = s.lines.iter().position(|l| l.statement).unwrap();
    let (a, resume) = studio::interrupt(
        &w,
        &c.nb,
        &o.id,
        line,
        "Why Postgres for the sync server?",
        None,
    )
    .unwrap();
    assert_eq!(resume, line);
    assert!(a.found);
    assert!(studio::interrupt(&w, &c.nb, &o.id, 9_999, "Why?", None).is_err());
}

#[test]
fn t23_quiz_grading_names_the_source_of_every_answer() {
    let c = corpus();
    let w = c.env.db.writer();
    let o = studio::generate(&w, &c.nb, "quiz", &json!({"count": 5}), T0).unwrap();
    let q: studio::Quiz = serde_json::from_value(o.body).unwrap();
    assert!(!q.questions.is_empty());
    for x in &q.questions {
        if x.kind == "multiple_choice" {
            assert_eq!(x.options.len(), 4);
            assert!(x.options.contains(&x.answer));
            assert!(x.prompt.contains("_____"));
        }
    }
    // right answers for all but the first
    let answers: Vec<String> = q
        .questions
        .iter()
        .enumerate()
        .map(|(i, x)| {
            if i == 0 {
                "wrong answer".into()
            } else {
                x.answer.clone()
            }
        })
        .collect();
    let r = studio::grade(&w, &c.nb, &o.id, &answers, T0).unwrap();
    assert_eq!(r.total as usize, q.questions.len());
    assert_eq!(r.score, r.total - 1);
    assert!(
        r.results.iter().all(|g| g.source.is_some()),
        "every answer has its source"
    );
    assert!(!r.results[0].correct);
    assert!(r.summary.contains(&format!("{} / {}", r.score, r.total)));
    assert_eq!(c.num("SELECT count(*) FROM quiz_attempts"), 1);
    assert!(studio::grade(&w, &c.nb, &o.id, &[], T0).is_err());
    drop(w);
    let fns: Vec<Footnote> = r.results.iter().filter_map(|g| g.source.clone()).collect();
    c.check_footnotes(&fns);
}

#[test]
fn card_suggestions_follow_the_quality_rules() {
    let c = corpus();
    let r = c.env.db.reader().unwrap();
    let cards = notebooks::card_suggestions(&r, &c.nb, 20).unwrap();
    assert!(!cards.is_empty());
    // D-090 (critic round 2 G2): every answer is a content phrase, never a stop word or fragment,
    // and a definition's subject is one too
    for x in &cards {
        if x.note_type == "cloze" {
            assert!(
                cortex_core::learn::phrase::kind_of(&x.back).is_some(),
                "not a content phrase: {:?}",
                x.back
            );
        }
        for bad in [
            "What is Nothing",
            "What are Two",
            "What is Since",
            "What is Ninety",
        ] {
            assert!(!x.front.contains(bad), "{}", x.front);
        }
    }
    assert!(
        cards.iter().any(|x| x.note_type == "basic"
            && x.front == "What is the mitochondria?"
            && x.back == "the powerhouse of the cell"),
        "{cards:#?}"
    );
    assert!(cards
        .iter()
        .any(|x| x.note_type == "cloze" && x.front.contains("{{c1::")));
    for x in &cards {
        assert!(studio::card_ok(x));
        // test 10: the evidence quote is verbatim in the source
        let text = match x.unit_type.as_str() {
            "record" => c
                .env
                .text("SELECT text FROM records WHERE id = ?1", &[&x.unit_id]),
            "note" => c
                .env
                .text("SELECT body_md FROM notes WHERE id = ?1", &[&x.unit_id]),
            _ => c.env.text(
                "SELECT rule || char(10) || mistake FROM lessons WHERE id = ?1",
                &[&x.unit_id],
            ),
        };
        assert!(text.contains(&x.quote));
        assert!(x.back.split_whitespace().count() <= 25);
        assert_ne!(x.source_id, c.secret);
        assert_ne!(x.source_id, c.budget);
    }
    // nothing was written: suggestions only (test 13)
    assert_eq!(c.num("SELECT count(*) FROM card_notes"), 0);
    // test 11: a yes/no question and a long answer are refused
    let mut bad = cards[0].clone();
    bad.note_type = "basic".into();
    bad.front = "Is the sky blue?".into();
    bad.back = "the colour".into();
    assert!(!studio::card_ok(&bad));
    bad.front = "What is the sky?".into();
    bad.back = "word ".repeat(26);
    assert!(!studio::card_ok(&bad));
    assert!(notebooks::card_suggestions(&r, &c.nb, 0).is_err());
}

#[test]
fn export_writes_a_self_contained_folder() {
    let c = corpus();
    let w = c.env.db.writer();
    studio::generate(&w, &c.nb, "briefing", &Value::Null, T0).unwrap();
    studio::generate(&w, &c.nb, "audio", &json!({"minutes": 3}), T0).unwrap();
    studio::generate(&w, &c.nb, "mindmap", &Value::Null, T0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let exports = dir.path().join("exports");
    let e = export::export(&w, &c.nb, &exports, T0).unwrap();
    assert!(export::is_export_folder(&e.folder));
    assert_eq!(std::path::Path::new(&e.path).parent().unwrap(), exports);
    let html = std::fs::read_to_string(exports.join(&e.folder).join("index.html")).unwrap();
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("Sync and study"));
    assert!(html.contains("We will use Postgres for the sync server because it scales."));
    assert!(!html.contains("<script"), "no script");
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "no outside link"
    );
    assert!(!html.contains("zebracorn"));
    let json: Value = serde_json::from_str(
        &std::fs::read_to_string(exports.join(&e.folder).join("notebook.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(json["outputs"].as_array().unwrap().len(), 3);
    assert!(e.files.iter().any(|f| f.starts_with("audio-script-")));
    let script =
        std::fs::read_to_string(exports.join(&e.folder).join("audio-script-2.txt")).unwrap();
    assert!(script.contains("VOICE_A:"));
    // a second export the same second gets its own folder
    let e2 = export::export(&w, &c.nb, &exports, T0).unwrap();
    assert_ne!(e2.folder, e.folder);
}

// ------------------------------------------------------------------------------------------------
// the model path of the studio outputs (D-081)
// ------------------------------------------------------------------------------------------------

/// The handle (`rN`) the material gives the passage holding `text` (`gaps`: the material of
/// "What is missing?", in time order).
fn handle(c: &Corpus, text: &str) -> String {
    handle_in(c, text, false)
}

fn handle_in(c: &Corpus, text: &str, gaps: bool) -> String {
    let r = c.env.db.reader().unwrap();
    let ctx = studio::Ctx::load(&r, &c.nb).unwrap();
    let mat = if gaps {
        notebooks::model::gaps_material(&ctx)
    } else {
        notebooks::model::material(&ctx, &ctx.all(), notebooks::model::MAX_ITEMS)
    };
    let i = mat
        .iter()
        .position(|(p, _)| ctx.ix.passages[*p].text.contains(text))
        .unwrap_or_else(|| panic!("{text} is not in the material"));
    format!("r{}", i + 1)
}

/// The built-in model as the test's provider: mode local, the built-in account, every space local.
fn local_model(c: &Corpus) -> cortex_core::llm::provider::FakeProvider {
    for conv in [&c.sync, &c.cells, &c.secret, &c.budget] {
        c.env.open_space(conv, "Work", "local_only");
    }
    c.env.set("memory.mode", &json!("local"));
    {
        let w = c.env.db.writer();
        cortex_core::llm::builtin::ensure_account(&w, 0).unwrap();
    }
    cortex_core::llm::provider::FakeProvider::local(cortex_core::llm::builtin::NAME, "qwen-test")
}

fn build_with(
    c: &Corpus,
    provider: &cortex_core::llm::provider::FakeProvider,
    kind: &str,
    options: &Value,
) -> studio::Built {
    let w = c.env.db.writer();
    let llm = Llm {
        conn: &w,
        clock: &c.env.clock,
        tok: &Words,
        sleeper: &c.env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider,
        escalate: None,
        local_available: !cortex_core::llm::provider::Provider::is_remote(provider),
    };
    studio::build(
        &w,
        &c.nb,
        kind,
        options,
        Some(AskModel { llm: &llm, route }),
        None,
    )
    .unwrap()
}

fn footnotes_of(body: &Value) -> Vec<Footnote> {
    serde_json::from_value(body["footnotes"].clone()).unwrap()
}

#[test]
fn model_quiz_mindmap_and_gaps_keep_only_items_with_a_true_quote() {
    let c = corpus();
    let provider = local_model(&c);
    let sqlite = handle(&c, "SQLite is enough");
    let wal = handle(&c, "write-ahead log");
    let daily = handle(&c, "short daily reviews");
    let hosting = handle_in(&c, "hosting of the sync server", true);
    // quiz: the second question quotes words that stand nowhere, so it is dropped
    provider.push_text(
        &json!({"questions": [
            {"question": "Which database does the note choose for the sync server?",
             "options": ["SQLite", "Postgres", "MySQL", "Redis"], "answer": 0,
             "evidence": [{"r": sqlite, "quote": "SQLite is enough"}]},
            {"question": "What colour is the sync server?",
             "options": ["Red", "Blue", "Green", "Grey"], "answer": 1,
             "evidence": [{"r": "r1", "quote": "the server is painted blue"}]}
        ]})
        .to_string(),
        200,
        80,
    );
    let q = build_with(&c, &provider, "quiz", &json!({"count": 5}));
    assert_eq!(q.body["made"]["by"], "model", "{}", q.body["made"]);
    assert_eq!(q.model.as_deref(), Some("qwen-test"));
    let qs = q.body["questions"].as_array().unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0]["answer"], "SQLite");
    assert_eq!(qs[0]["options"].as_array().unwrap().len(), 4);
    assert!(q.body["made"]["note"].as_str().unwrap().contains("1 item"));
    let f = footnotes_of(&q.body);
    assert!(f[0].quote.contains("SQLite is enough"));
    c.check_footnotes(&f);
    assert!(provider.seen_text().contains("multiple-choice quiz"));

    // mind map: a node whose quote is not in its item is dropped; labels are the model's
    provider.push_text(
        &json!({"topics": [
            {"label": "Sync server", "evidence": [{"r": wal, "quote": "keeps a write-ahead log"}],
             "children": []},
            {"label": "Spaced repetition", "evidence": [{"r": daily, "quote": "short daily reviews"}],
             "children": [{"label": "Moon cheese", "evidence": [{"r": "r1", "quote": "made of cheese, surely"}]}]}
        ]})
        .to_string(),
        200,
        60,
    );
    let m = build_with(&c, &provider, "mindmap", &json!({}));
    assert_eq!(m.body["made"]["by"], "model");
    let topics = m.body["root"]["children"].as_array().unwrap();
    let labels: Vec<&str> = topics
        .iter()
        .map(|t| t["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["Sync server", "Spaced repetition"]);
    assert!(topics[1]["children"].as_array().unwrap().is_empty());
    assert_eq!(
        topics[0]["question"],
        "What do my sources say about sync server?"
    );
    c.check_footnotes(&footnotes_of(&m.body));

    // what is missing: an assistant's offer is never an open question
    provider.push_text(
        &json!({"open": [
            {"question": "How much does hosting the sync server cost per month?",
             "why": "The question was asked and never answered.",
             "evidence": [{"r": hosting, "quote": "How much does the hosting of the sync server cost"}]},
            {"question": "Want me to draft the schema next?",
             "why": "An offer.",
             "evidence": [{"r": hosting, "quote": "How much does the hosting of the sync server cost"}]}
        ]})
        .to_string(),
        200,
        60,
    );
    let g = build_with(&c, &provider, "gaps", &json!({}));
    assert_eq!(g.body["made"]["by"], "model");
    let first = &g.body["sections"][0];
    assert_eq!(first["heading"], "Questions your sources leave open");
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert_eq!(g.body["research"].as_array().unwrap().len(), 1);
    assert_eq!(g.body["research"][0]["needs_consent"], true);
    c.check_footnotes(&footnotes_of(&g.body));
    assert_eq!(provider.calls(), 3);
}

#[test]
fn model_quiz_with_twin_options_gets_one_repair() {
    let c = corpus();
    let provider = local_model(&c);
    let sqlite = handle(&c, "SQLite is enough");
    let bad = json!({"questions": [{"question": "Which database does the note choose?",
        "options": ["SQLite", "sqlite", "MySQL", "Redis"], "answer": 0,
        "evidence": [{"r": sqlite, "quote": "SQLite is enough"}]}]});
    let good = json!({"questions": [{"question": "Which database does the note choose?",
        "options": ["SQLite", "Postgres", "MySQL", "Redis"], "answer": 0,
        "evidence": [{"r": sqlite, "quote": "SQLite is enough"}]}]});
    provider.push_text(&bad.to_string(), 200, 60);
    provider.push_text(&good.to_string(), 200, 60);
    let q = build_with(&c, &provider, "quiz", &json!({"count": 5}));
    assert_eq!(provider.calls(), 2, "one repair turn");
    assert_eq!(q.body["made"]["by"], "model");
    assert!(provider
        .seen_text()
        .contains("the four options must differ"));
}

#[test]
fn without_a_model_the_outputs_say_they_were_laid_out_by_rules() {
    let c = corpus();
    for kind in ["quiz", "mindmap", "gaps", "briefing"] {
        let b = studio::build(
            &c.env.db.reader().unwrap(),
            &c.nb,
            kind,
            &json!({}),
            None,
            None,
        )
        .unwrap();
        assert_eq!(b.body["made"]["by"], "rules", "{kind}");
        assert_eq!(
            b.body["made"]["note"], "Laid out by rules \u{2014} no model ran.",
            "{kind}"
        );
        assert!(b.model.is_none());
    }
    // a model that may not run (AI off): the reason is kept, nothing was sent
    let provider = cortex_core::llm::provider::FakeProvider::local(
        cortex_core::llm::builtin::NAME,
        "qwen-test",
    );
    c.env.set("memory.mode", &json!("no_ai"));
    let b = build_with(&c, &provider, "quiz", &json!({"count": 5}));
    assert_eq!(b.body["made"]["by"], "rules");
    assert!(b.body["made"]["note"]
        .as_str()
        .unwrap()
        .contains("AI is off for this step"));
    assert_eq!(provider.calls(), 0);
}

#[test]
fn model_on_the_cloud_path_never_sees_a_secret_of_the_sources() {
    let c = corpus();
    let key = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWx0123";
    c.env.talk(
        "keys",
        None,
        T0 + 80 * DAY,
        &[(
            "user",
            "For the sync server deploy with sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWx0123 and then tell me.",
        )],
        false,
    );
    let keys = conv_of(&c.env, "keys");
    notebooks::add_source(&c.env.db.writer(), &c.nb, None, &keys, T0).unwrap();
    for conv in [&c.sync, &c.cells, &c.secret, &c.budget, &keys] {
        c.env.open_space(conv, "Work", "all");
    }
    let (provider, _account) = c.env.api();
    provider.push_text(&json!({"open": []}).to_string(), 100, 10);
    let g = build_with(&c, &provider, "gaps", &json!({}));
    assert_eq!(provider.calls(), 1);
    let seen = provider.seen_text();
    assert!(!seen.contains(key), "the key never leaves");
    assert!(seen.contains("\u{2039}secret:api_key\u{203a}"));
    assert!(!seen.contains("zebracorn"), "outside the notebook");
    assert!(!seen.contains("quokka"), "switched off");
    // an empty answer is still the model's: nothing open, the rules' other sections stay
    assert_eq!(g.body["made"]["by"], "model");
}

/// A voice on this Mac that writes half a second of silence per line (the real one is `say`).
#[cfg(target_os = "macos")]
struct Quiet;
#[cfg(target_os = "macos")]
impl cortex_core::studio::voice::Voice for Quiet {
    fn engine(&self) -> String {
        "local_macos".into()
    }
    fn is_external(&self) -> bool {
        false
    }
    fn render(
        &self,
        _text: &str,
        _voice: &str,
        _wpm: u32,
        out: &std::path::Path,
    ) -> cortex_core::Result<()> {
        use cortex_core::studio::voice::{write_aiff, Pcm};
        std::fs::write(out, write_aiff(&Pcm::silence(1, 22_050, 500)))?;
        Ok(())
    }
}

/// A voice that sends the text away (an external service).
#[cfg(target_os = "macos")]
struct Cloud;
#[cfg(target_os = "macos")]
impl cortex_core::studio::voice::Voice for Cloud {
    fn engine(&self) -> String {
        "external_elevenlabs".into()
    }
    fn is_external(&self) -> bool {
        true
    }
    fn render(&self, _: &str, _: &str, _: u32, _: &std::path::Path) -> cortex_core::Result<()> {
        panic!("never called")
    }
}

/// N1: the overview is read aloud into one file, every line with its start and end, so the player
/// can show the line being read and "Interrupt and ask" knows where it stopped.
// the local voice is macOS's (`say`, `afinfo`)
#[cfg(target_os = "macos")]
#[test]
fn the_audio_overview_is_read_by_a_local_voice_line_by_line() {
    let c = corpus();
    let b = studio::build(
        &c.env.db.reader().unwrap(),
        &c.nb,
        "audio",
        &json!({"minutes": 3}),
        None,
        None,
    )
    .unwrap();
    let mut script: studio::Script = serde_json::from_value(b.body).unwrap();
    assert!(script.words <= script.target_words, "never past the length");
    let home = tempfile::tempdir().unwrap();
    studio::voice_over(&mut script, &Quiet, home.path(), "nb-test").unwrap();
    let file = script.file.clone().unwrap();
    assert_eq!(file, "Notebooks/nb-test.m4a");
    assert!(home.path().join(&file).is_file());
    let mut last_end = -1;
    for l in &script.lines {
        let (a, e) = (l.start_ms.unwrap(), l.end_ms.unwrap());
        assert!(a > last_end && e - a >= 490, "{a}..{e}");
        last_end = e;
    }
    assert!(script.duration_ms.unwrap() >= last_end - 50);
    assert_eq!(script.voice.engine, "local_macos");
    assert_eq!(script.voice.calls_made, 0);
    // a voice that sends the text away is refused for notebooks
    assert!(studio::voice_over(&mut script, &Cloud, home.path(), "x").is_err());
}

/// The rules check the model's Compare: a pair whose own words disagree ("We will use Postgres" /
/// "We will not use Postgres") is a contradiction, even when the model saw none.
#[test]
fn rules_add_the_contradiction_a_model_missed() {
    let c = corpus();
    let provider = local_model(&c);
    provider.push_text(
        &json!({"differ": [], "agree": [], "only_a": [], "only_b": []}).to_string(),
        200,
        20,
    );
    let b = build_with(&c, &provider, "compare", &json!({"a": c.sync, "b": c.note}));
    assert_eq!(b.body["made"]["by"], "model", "{}", b.body["made"]);
    let first = &b.body["sections"][0];
    assert_eq!(first["heading"], "Contradictions");
    let it = &first["items"][0];
    assert!(
        it["label"].as_str().unwrap().ends_with("found by rules"),
        "{it}"
    );
    assert_eq!(it["refs"].as_array().unwrap().len(), 2);
    c.check_footnotes(&footnotes_of(&b.body));
}
