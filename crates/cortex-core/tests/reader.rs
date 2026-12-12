//! Reader and Daily Review (02 §8, 15 A4): saving a page (an invented fetcher, nothing goes to the
//! network), paragraphs as quoted records, highlights sealed as the person's act, margin notes,
//! CONNECTED, the seeded daily draw and the hand-over to Learn. The numbers in the names are the
//! tests of 02 "Tests & Abnahme" they cover.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::manual_contains,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::ledger::Ledger;
use cortex_core::reader::{self, review, Fetcher};
use lessons_common::*;
use std::cell::RefCell;

const PAGE: &str = r#"<html><head><title>Why local-first software wins</title>
<meta property="og:site_name" content="Field Notes"></head><body>
<nav>Home · About · Subscribe</nav>
<article><h1>Why local-first software wins</h1>
<p>Local-first software keeps the primary copy of your data on your own device, so it works offline and stays fast.</p>
<p>Sync happens in the background: a sync server only relays encrypted changes between devices.</p>
<h2>Conflicts</h2>
<p>Conflict-free replicated data types let two devices edit the same document without a central lock.</p>
<p>The hardest part is not the algorithm but explaining a merged result to the person who sees it.</p>
</article><footer>© Field Notes</footer></body></html>"#;

/// An invented web: one page, every request logged.
struct FakeFetcher {
    asked: RefCell<Vec<String>>,
}

impl Fetcher for FakeFetcher {
    fn fetch(&self, url: &str) -> cortex_core::Result<(String, String)> {
        self.asked.borrow_mut().push(url.to_string());
        Ok((PAGE.to_string(), url.to_string()))
    }
}

fn tx<T>(env: &Env, f: impl FnOnce(&rusqlite::Connection, &Ledger<'_>) -> T) -> T {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let out = f(&tx, &l);
    drop(l);
    tx.commit().unwrap();
    out
}

fn save(env: &Env, f: &FakeFetcher) -> reader::Item {
    tx(env, |c, l| {
        reader::save_url(c, l, f, "https://fieldnotes.example/local-first", env.now()).unwrap()
    })
}

#[test]
fn t31_paragraphs_are_quoted_records_and_a_highlight_is_the_persons_act() {
    let env = bare();
    let f = FakeFetcher {
        asked: RefCell::new(Vec::new()),
    };
    let it = save(&env, &f);
    assert_eq!(f.asked.borrow().len(), 1, "loaded once, on Save");
    assert_eq!(it.title, "Why local-first software wins");
    assert_eq!(it.site.as_deref(), Some("Field Notes"));
    assert_eq!(it.kind, "article");
    let a = reader::article(&env.db.writer(), &it.id).unwrap();
    let texts: Vec<&str> = a.paragraphs.iter().map(|p| p.text.as_str()).collect();
    assert!(texts
        .iter()
        .any(|t| t.starts_with("Local-first software keeps")));
    assert!(texts.iter().any(|t| *t == "Conflicts"), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t.contains("Subscribe")),
        "navigation is not the article"
    );
    // every paragraph a record: speaker other, author quoted, source reader, sealed quoted
    for p in &a.paragraphs {
        let row = env.rows(&format!(
            "SELECT r.speaker, r.author, s.kind, l.author FROM records r JOIN sources s ON s.id = r.source_id \
               JOIN ledger_entries l ON l.seq = r.ledger_seq WHERE r.id = '{}'",
            p.record_id
        ));
        assert_eq!(
            row[0].as_array().unwrap(),
            &["other", "quoted", "reader", "quoted"]
        );
    }
    // saving the same address again loads nothing and makes nothing new
    let again = save(&env, &f);
    assert_eq!(again.id, it.id);
    assert_eq!(f.asked.borrow().len(), 1);
    // highlight words of the first paragraph
    let p0 = a
        .paragraphs
        .iter()
        .find(|p| p.text.starts_with("Local-first"))
        .unwrap();
    let start = p0.text.find("works offline").unwrap();
    let h = tx(&env, |c, l| {
        reader::add_highlight(
            c,
            l,
            &it.id,
            &p0.record_id,
            start,
            start + "works offline and stays fast".len(),
            env.now(),
        )
        .unwrap()
    });
    assert_eq!(h.text, "works offline and stays fast");
    let led = env.rows(&format!(
        "SELECT l.author, l.op, r.author, r.text FROM ledger_entries l JOIN records r ON r.ledger_seq = l.seq WHERE r.id = '{}'",
        h.record_id
    ));
    assert_eq!(&led[0].as_array().unwrap()[..3], &["human", "add", "human"]);
    assert_eq!(
        led[0][3],
        "\u{201c}works offline and stays fast\u{201d} \u{2014} Why local-first software wins \u{b7} https://fieldnotes.example/local-first"
    );
    // the paragraph it marks stays quoted
    assert_eq!(
        env.text("SELECT author FROM records WHERE id = ?1", &[&p0.record_id]),
        "quoted"
    );
    // a margin note is the person's own record, linked to the highlight
    let h = tx(&env, |c, l| {
        reader::add_note(
            c,
            l,
            &h.id,
            "This is why CORTEX keeps the record on the Mac.",
            env.now(),
        )
        .unwrap()
    });
    assert_eq!(h.notes.len(), 1);
    assert_eq!(
        env.text(
            "SELECT author FROM records WHERE id = ?1",
            &[&h.notes[0].record_id]
        ),
        "human"
    );
    assert_eq!(
        env.num("SELECT count(*) FROM links WHERE from_id = ?1 AND to_type = 'highlight' AND rel = 'relates_to'", &[&h.notes[0].record_id]),
        1
    );
    // out of range, other article: refused
    assert!(tx(&env, |c, l| reader::add_highlight(
        c,
        l,
        &it.id,
        &p0.record_id,
        5,
        100_000,
        env.now()
    ))
    .is_err());
    // progress is layout: no ledger entry
    let before = env.num("SELECT count(*) FROM ledger_entries", &[]);
    reader::set_progress(&env.db.writer(), &it.id, 0.4, 2, env.now()).unwrap();
    assert_eq!(env.num("SELECT count(*) FROM ledger_entries", &[]), before);
    assert_eq!(reader::item(&env.db.writer(), &it.id).unwrap().position, 2);
    // MCP `highlights(query?, since?)`
    let found = reader::highlights(&env.db.writer(), Some("offline"), None, 10).unwrap();
    assert_eq!(found.len(), 1);
    assert!(
        reader::highlights(&env.db.writer(), Some("penguins"), None, 10)
            .unwrap()
            .is_empty()
    );
    env.verify_ok();
}

#[test]
fn connected_shows_own_entries_never_other_reader_text() {
    let env = bare();
    env.talk(
        "sync",
        None,
        T0,
        &[
            (
                "user",
                "Our sync server only relays encrypted changes between devices.",
            ),
            ("assistant", "Penguins sleep standing up on the ice."),
        ],
        false,
    );
    let f = FakeFetcher {
        asked: RefCell::new(Vec::new()),
    };
    let it = save(&env, &f);
    let a = reader::article(&env.db.writer(), &it.id).unwrap();
    let p = a
        .paragraphs
        .iter()
        .find(|p| p.text.starts_with("Sync happens"))
        .unwrap();
    let c = reader::connected_to(&env.db.writer(), &p.record_id).unwrap();
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].text.starts_with("Our sync server only relays"));
    assert!(c.len() <= reader::CONNECTED_MAX);
}

fn highlights(env: &Env, n: usize) -> Vec<String> {
    let f = FakeFetcher {
        asked: RefCell::new(Vec::new()),
    };
    let it = save(env, &f);
    let a = reader::article(&env.db.writer(), &it.id).unwrap();
    let mut ids = Vec::new();
    for i in 0..n {
        let p = &a.paragraphs[i % a.paragraphs.len()];
        let len = p.text.chars().count();
        let start = (i / a.paragraphs.len()) * 3;
        if start + 4 >= len {
            continue;
        }
        let h = tx(env, |c, l| {
            reader::add_highlight(c, l, &it.id, &p.record_id, start, len, env.now()).unwrap()
        });
        ids.push(h.id);
    }
    ids
}

#[test]
fn t32_the_daily_review_draws_the_same_five_for_the_same_day() {
    let env = bare();
    let ids = highlights(&env, 12);
    assert!(ids.len() >= 10, "{}", ids.len());
    let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
    // three weeks later
    let now = env.now() + 21 * DAY;
    let (day, start) = review::review_day(now, &tz);
    let w: Vec<(String, f64)> = review::weights(&env.db.writer(), now, start)
        .unwrap()
        .into_iter()
        .map(|x| (x.id, x.w))
        .collect();
    assert!(w.iter().all(|(_, x)| *x > 0.0));
    let a = review::pick(&w, &day, 5);
    let b = review::pick(&w, &day, 5);
    assert_eq!(a, b, "same date seed, same five");
    assert_eq!(a.len(), 5);
    // the session keeps the day's draw; acting on one does not change the others
    let s1 = review::session(&env.db.writer(), now, &tz).unwrap();
    let drawn: Vec<String> = s1.cards.iter().map(|c| c.highlight.id.clone()).collect();
    assert_eq!(drawn, a);
    review::act(&env.db.writer(), &drawn[0], "keep", now).unwrap();
    review::act(&env.db.writer(), &drawn[1], "less", now).unwrap();
    let s2 = review::session(&env.db.writer(), now + 60_000, &tz).unwrap();
    assert_eq!(
        s2.cards
            .iter()
            .map(|c| c.highlight.id.clone())
            .collect::<Vec<_>>(),
        drawn[2..].to_vec()
    );
    assert_eq!(s2.done, 2);
    let st = |id: &str| -> f64 {
        env.rows(&format!(
            "SELECT strength FROM highlights WHERE id = '{id}'"
        ))[0][0]
            .as_f64()
            .unwrap()
    };
    assert!((st(&drawn[0]) - 1.25).abs() < 1e-9);
    assert!((st(&drawn[1]) - 0.8).abs() < 1e-9);
    // a copy of the record on the same day draws the same five
    let w2: Vec<(String, f64)> = w.iter().rev().cloned().collect();
    assert_eq!(
        review::pick(&w2, &day, 5),
        a,
        "independent of the order rows come in"
    );
    // all done: the empty line
    for id in &drawn[2..] {
        review::act(&env.db.writer(), id, "done", now).unwrap();
    }
    let s3 = review::session(&env.db.writer(), now + 120_000, &tz).unwrap();
    assert!(s3.cards.is_empty());
    assert_eq!(
        s3.empty.as_deref(),
        Some(
            format!(
                "Nothing to review today. {} highlights rest until they matter again.",
                ids.len()
            )
            .as_str()
        )
    );
    // the next day draws again (the shown ones rest a while: their age factor starts at zero)
    let s4 = review::session(&env.db.writer(), now + DAY, &tz).unwrap();
    assert_ne!(s4.day, s3.day);
}

#[test]
fn turn_into_card_makes_an_accepted_cloze_in_learn_that_follows_its_highlight() {
    let env = bare();
    let ids = highlights(&env, 3);
    let now = env.now() + 40 * DAY;
    let r = review::act(&env.db.writer(), &ids[0], "card", now).unwrap();
    let card = r["card_note_id"].as_str().unwrap().to_string();
    assert_eq!(
        env.text(
            "SELECT note_type_id FROM card_notes WHERE id = ?1",
            &[&card]
        ),
        "cloze"
    );
    assert_eq!(
        env.text("SELECT source_type FROM card_notes WHERE id = ?1", &[&card]),
        "highlight"
    );
    assert_eq!(
        env.text("SELECT source_id FROM card_notes WHERE id = ?1", &[&card]),
        ids[0]
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM card_notes WHERE id = ?1 AND accepted_at IS NOT NULL",
            &[&card]
        ),
        1
    );
    assert!(
        env.num(
            "SELECT count(*) FROM cards WHERE card_note_id = ?1",
            &[&card]
        ) >= 1,
        "a real card, scheduled by Learn"
    );
    assert!(env
        .text("SELECT fields_json FROM card_notes WHERE id = ?1", &[&card])
        .contains("{{c1::"));
    // the same highlight twice: the same card
    let again = review::act(&env.db.writer(), &ids[0], "card", now + 1).unwrap();
    assert_eq!(again["card_note_id"].as_str(), Some(card.as_str()));
    // the highlight's record forgotten: highlight and card go (02 test 23)
    let rec = env.text("SELECT record_id FROM highlights WHERE id = ?1", &[&ids[0]]);
    tx(&env, |c, l| {
        cortex_core::forget::forget(c, l, &rec, env.now()).unwrap()
    });
    assert_eq!(
        env.num("SELECT count(*) FROM highlights WHERE id = ?1", &[&ids[0]]),
        0
    );
    assert_eq!(
        env.num("SELECT count(*) FROM card_notes WHERE id = ?1", &[&card]),
        0
    );
}

#[test]
fn text_and_files_go_into_the_reader_too() {
    let env = bare();
    let it = tx(&env, |c, l| {
        reader::save_text(
            c,
            l,
            "",
            "A pasted essay about sync.\n\nIt has two paragraphs.",
            env.now(),
        )
        .unwrap()
    });
    assert_eq!(it.title, "A pasted essay about sync.");
    assert_eq!(it.paragraphs, 2);
    let dir = tempfile::tempdir().unwrap();
    let html = dir.path().join("saved.html");
    std::fs::write(&html, PAGE).unwrap();
    let it2 = tx(&env, |c, l| {
        reader::save_file(c, l, &html, env.now()).unwrap()
    });
    assert_eq!(it2.title, "Why local-first software wins");
    let bad = dir.path().join("x.exe");
    std::fs::write(&bad, "x").unwrap();
    assert!(tx(&env, |c, l| reader::save_file(c, l, &bad, env.now())).is_err());
    assert_eq!(reader::list(&env.db.writer(), 10).unwrap().len(), 2);
}
