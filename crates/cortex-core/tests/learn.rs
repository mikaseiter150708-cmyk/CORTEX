//! Learn in the record (spec/15 Part A): note types and card generation (tests 3, 4), the study
//! queue with limits, filtered decks and search (test 9), answer/undo (test 14), leeches (test 8),
//! cards from the record as proposals (tests 10–13), statistics and the forgetting map against SQL
//! (tests 15, 24), the optimiser (test 6), Anki packages (test 1 and the round trip of test 2),
//! CSV, and the AnkiConnect-compatible API (test 16).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::similar_names,
    clippy::items_after_statements,
    clippy::bool_to_int_with_if,
    clippy::manual_assert,
    reason = "tests: Anki ids as Anki writes them, short names in formulas"
)]

use cortex_core::db::Db;
use cortex_core::learn::fsrs::{Params, Rating};
use cortex_core::learn::sched::{Algo, Days};
use cortex_core::learn::store::{self, NewNote};

use cortex_core::learn::{ankiconnect, apkg, csv, optimize, search, stats, suggest, Env};
use rusqlite::{params, Connection};
use serde_json::json;
use std::io::Write as _;

const T0: i64 = 1_767_268_800_000; // 2026-01-01 12:00 UTC

fn open() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[3u8; 32]).unwrap();
    (dir, db)
}

fn env(now: i64) -> Env {
    Env::new(now, Days::new(jiff::tz::TimeZone::UTC, 4))
}

fn basic(c: &Connection, deck: &str, front: &str, back: &str) -> (String, Vec<String>) {
    store::add_note(
        c,
        &NewNote {
            note_type: "basic".into(),
            deck_id: deck.into(),
            fields: vec![front.into(), back.into()],
            created_by: "user".into(),
            ..NewNote::default()
        },
        T0,
    )
    .unwrap()
}

fn no_fuzz(c: &Connection, deck: &str) {
    let mut cfg = store::deck_config(c, deck).unwrap();
    cfg.fuzz = false;
    store::set_deck_config(c, deck, &cfg).unwrap();
}

#[test]
fn cloze_with_two_deletions_makes_two_cards_nested_correct() {
    // 15 test 3
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Uni::Bio", T0).unwrap();
    let (_, cards) = store::add_note(
        &c,
        &NewNote {
            note_type: "cloze".into(),
            deck_id: deck.clone(),
            fields: vec![
                "{{c1::Mitochondria {{c2::make ATP}}}} in cells".into(),
                String::new(),
            ],
            created_by: "user".into(),
            ..NewNote::default()
        },
        T0,
    )
    .unwrap();
    assert_eq!(cards.len(), 2);
    let e = env(T0);
    let one = store::render(&c, &e, &cards[0]).unwrap();
    let two = store::render(&c, &e, &cards[1]).unwrap();
    assert_eq!(one.question, "<span class=\"cloze\">[...]</span> in cells");
    assert_eq!(
        two.question,
        "Mitochondria <span class=\"cloze\">[...]</span> in cells"
    );
    assert!(two.answer.contains("<span class=\"cloze\">make ATP</span>"));
    // the parent deck exists and holds the subdeck's cards
    let parent = store::deck_by_name(&c, "Uni").unwrap().unwrap();
    assert_eq!(store::counts(&c, &e, &parent).unwrap().total, 2);
}

#[test]
fn image_occlusion_hide_one_reveals_only_its_mask() {
    // 15 test 4
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Anatomy", T0).unwrap();
    let occ = "{{c1::image-occlusion:rect:left=.1:top=.1:width=.2:height=.1:oi=0}}\
               {{c2::image-occlusion:rect:left=.5:top=.4:width=.2:height=.1:oi=0}}\
               {{c3::image-occlusion:ellipse:left=.3:top=.7:rx=.05:ry=.05:oi=0}}";
    let (_, cards) = store::add_note(
        &c,
        &NewNote {
            note_type: "image_occlusion".into(),
            deck_id: deck,
            fields: vec![occ.into(), "<img src=\"heart.png\">".into(), "Heart".into()],
            created_by: "user".into(),
            ..NewNote::default()
        },
        T0,
    )
    .unwrap();
    assert_eq!(cards.len(), 3, "one card per mask");
    let e = env(T0);
    for (i, id) in cards.iter().enumerate() {
        let r = store::render(&c, &e, id).unwrap();
        let n = i + 1;
        // question: only this card's mask covers (hide one)
        assert_eq!(r.question.matches("io-active").count(), 1, "card {n}");
        assert!(r.question.contains(&format!("data-n=\"{n}\"")));
        assert_eq!(r.question.matches("io-covered").count(), 0);
        // answer: that mask is open, nothing else covers
        assert!(!r.answer.contains("io-active"));
        assert!(!r.answer.contains("io-covered"));
        assert!(r.question.contains("Heart"));
    }
}

#[test]
fn own_note_type_with_anki_template_syntax() {
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Vocab", T0).unwrap();
    let nt = store::create_note_type(
        &c,
        "Word",
        &["Word".into(), "Meaning".into(), "Example".into()],
        &[store::Tpl {
            name: "Recognise".into(),
            qfmt: "{{Word}}{{#Example}}<br><i>{{Example}}</i>{{/Example}}".into(),
            afmt: "{{FrontSide}}<hr id=answer>{{Meaning}} {{type:Meaning}}".into(),
        }],
        ".card{}",
        "standard",
        T0,
    )
    .unwrap();
    let (_, cards) = store::add_note(
        &c,
        &NewNote {
            note_type: "Word".into(),
            deck_id: deck,
            fields: vec!["Haus".into(), "house".into(), String::new()],
            created_by: "user".into(),
            ..NewNote::default()
        },
        T0,
    )
    .unwrap();
    assert_eq!(cards.len(), 1);
    let r = store::render(&c, &env(T0), &cards[0]).unwrap();
    assert_eq!(r.question, "Haus");
    assert!(r.answer.starts_with("Haus<hr id=answer>house"));
    assert_eq!(r.type_answer.as_deref(), Some("house"));
    assert_eq!(r.note_type, "Word");
    assert!(nt.starts_with("ntp_"));
}

#[test]
fn queue_limits_answer_undo_bury_and_day_change() {
    // 15 test 14 (U restores exactly), siblings buried, limits
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Bio", T0).unwrap();
    no_fuzz(&c, &deck);
    let (_, rev) = store::add_note(
        &c,
        &NewNote {
            note_type: "basic_reversed".into(),
            deck_id: deck.clone(),
            fields: vec!["ATP".into(), "energy currency".into()],
            created_by: "user".into(),
            ..NewNote::default()
        },
        T0,
    )
    .unwrap();
    assert_eq!(rev.len(), 2);
    let mut cfg = store::deck_config(&c, &deck).unwrap();
    cfg.new_per_day = 3;
    store::set_deck_config(&c, &deck, &cfg).unwrap();
    for i in 0..5 {
        basic(&c, &deck, &format!("q{i}"), &format!("a{i}"));
    }
    let e = env(T0);
    let counts = store::counts(&c, &e, &deck).unwrap();
    assert_eq!(counts.new, 3, "limit of new cards");
    assert_eq!(counts.total, 7);
    let first = store::next_card(&c, &e, &deck).unwrap().unwrap();
    assert_eq!(first, rev[0]);
    let before = store::card(&c, &first).unwrap();
    let a = store::answer(&c, &e, &first, Rating::Good, Some(4000), false).unwrap();
    assert_eq!(a.buried, vec![rev[1].clone()], "the sibling is buried");
    assert!(store::card(&c, &rev[1]).unwrap().buried_until.is_some());
    // U: the card and its sibling are as before, the review is gone
    assert_eq!(
        store::undo_last(&c).unwrap().as_deref(),
        Some(first.as_str())
    );
    let after = store::card(&c, &first).unwrap();
    assert_eq!(after.sched, before.sched);
    assert!(store::card(&c, &rev[1]).unwrap().buried_until.is_none());
    let n: i64 = c
        .query_row("SELECT count(*) FROM reviews", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    // study the first card to review: Good, Good → graduates with FSRS's interval; due at 04:00 of
    // that day, not at 23:00 the evening before (15 test 7)
    store::answer(&c, &e, &first, Rating::Good, None, false).unwrap();
    let e2 = env(T0 + 600_000);
    store::answer(&c, &e2, &first, Rating::Good, None, false).unwrap();
    let card = store::card(&c, &first).unwrap();
    assert_eq!(card.sched.state, cortex_core::learn::State::Review);
    let d = card.sched.interval_days as i64;
    assert!(d >= 1);
    let late = env(T0 + 11 * 3_600_000 + (d - 1) * 86_400_000); // 23:00 UTC the evening before
    assert!(search::find_cards(&c, &late, "is:due")
        .unwrap()
        .iter()
        .all(|x| x != &first));
    let next_morning = env(T0 + 16 * 3_600_000 + (d - 1) * 86_400_000); // 04:00 of the due day
    let due = search::find_cards(&c, &next_morning, "is:due").unwrap();
    assert!(due.contains(&first), "due at 04:00 of its day");
    // bury, suspend, flag, comment
    store::bury(&c, &e, &rev[1]).unwrap();
    assert!(search::find_cards(&c, &e, "is:buried")
        .unwrap()
        .contains(&rev[1]));
    store::suspend(&c, &rev[1], true).unwrap();
    assert_eq!(
        search::find_cards(&c, &e, "is:suspended").unwrap(),
        vec![rev[1].clone()]
    );
    store::flag(&c, &first, 1).unwrap();
    assert_eq!(
        search::find_cards(&c, &e, "flag:1").unwrap(),
        vec![first.clone()]
    );
    store::set_comment(&c, &first, Some("check the textbook")).unwrap();
    assert_eq!(
        store::card(&c, &first).unwrap().comment.as_deref(),
        Some("check the textbook")
    );
}

#[test]
fn cram_changes_nothing_and_leech_suggests_a_rewrite() {
    // 15 A3 cram; test 8
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Chem", T0).unwrap();
    store::set_scheduler(&c, &deck, Algo::Sm2, 0.9, None).unwrap();
    no_fuzz(&c, &deck);
    let (_, ids) = basic(&c, &deck, "pKa of acetic acid", "4.76");
    let id = ids[0].clone();
    let before = store::card(&c, &id).unwrap().sched;
    let a = store::answer(&c, &env(T0), &id, Rating::Easy, None, true).unwrap();
    assert_eq!(a.card, before, "cram leaves the schedule alone");
    // graduate, then forget it eight times
    let mut now = T0;
    store::answer(&c, &env(now), &id, Rating::Easy, None, false).unwrap();
    let mut suggestion = None;
    for _ in 0..8 {
        now += 5 * 86_400_000;
        let r = store::answer(&c, &env(now), &id, Rating::Again, None, false).unwrap();
        if r.suggestion.is_some() {
            suggestion = r.suggestion;
        }
        store::answer(&c, &env(now + 600_000), &id, Rating::Good, None, false).unwrap();
    }
    let card = store::card(&c, &id).unwrap();
    assert_eq!(card.sched.lapses, 8);
    assert!(card.sched.leech);
    assert!(suggestion.unwrap().contains("Rewrite it"));
    let tags: String = c
        .query_row(
            "SELECT tags FROM card_notes WHERE id = ?1",
            [&card.note_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tags, "leech");
    assert_eq!(
        search::find_cards(&c, &env(now), "is:leech").unwrap(),
        vec![id]
    );
}

#[test]
fn filtered_deck_holds_exactly_the_due_bio_cards() {
    // 15 test 9
    let (_d, db) = open();
    let c = db.writer();
    let bio = store::create_deck(&c, "Bio", T0).unwrap();
    let cells = store::create_deck(&c, "Bio::Cells", T0).unwrap();
    let chem = store::create_deck(&c, "Chem", T0).unwrap();
    let mut due_bio = Vec::new();
    for (i, deck) in [&bio, &cells, &chem, &bio, &cells].iter().enumerate() {
        let (_, ids) = basic(&c, deck, &format!("q{i}"), &format!("a{i}"));
        // make it a review card; even ones due yesterday, odd ones in five days
        let due = if i % 2 == 0 {
            T0 - 86_400_000
        } else {
            T0 + 5 * 86_400_000
        };
        c.execute(
            "UPDATE cards SET state = 'review', due_at = ?2, interval_days = 3, stability = 3, difficulty = 5,
               last_review_at = ?3 WHERE id = ?1",
            params![ids[0], due, T0 - 4 * 86_400_000],
        )
        .unwrap();
        if i % 2 == 0 && *deck != &chem {
            due_bio.push(ids[0].clone());
        }
    }
    let e = env(T0);
    let f = store::create_filtered(
        &c,
        "Bio due",
        &store::Filtered {
            search: "deck:Bio is:due".into(),
            limit: 100,
            reschedule: true,
        },
        T0,
    )
    .unwrap();
    let mut got = store::filtered_cards(&c, &e, &f).unwrap();
    got.sort();
    due_bio.sort();
    assert_eq!(got, due_bio);
    // reference query
    let reference: Vec<String> = c
        .prepare(
            "SELECT c.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id JOIN decks d ON d.id = n.deck_id
             WHERE (d.name = 'Bio' OR d.name LIKE 'Bio::%') AND c.state = 'review' AND c.due_at < ?1 ORDER BY c.id",
        )
        .unwrap()
        .query_map([e.tomorrow_start()], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(got, reference);
    assert_eq!(store::counts(&c, &e, &f).unwrap().review, 2);
    assert!(store::next_card(&c, &e, &f).unwrap().is_some());
    // more of the search syntax
    assert_eq!(search::find_cards(&c, &e, "deck:Chem").unwrap().len(), 1);
    assert_eq!(search::find_cards(&c, &e, "-deck:Bio").unwrap().len(), 1);
    assert_eq!(
        search::find_cards(&c, &e, "prop:ivl>=3 deck:Bio::Cells")
            .unwrap()
            .len(),
        2
    );
    assert_eq!(search::find_cards(&c, &e, "q1 or q2").unwrap().len(), 2);
    assert_eq!(search::find_cards(&c, &e, "front:q3").unwrap().len(), 1);
    assert_eq!(search::find_cards(&c, &e, "prop:due=5").unwrap().len(), 2);
}

fn setup_note_source(c: &Connection) -> String {
    // a Hub note with definitional sentences; quotes must come from its body
    c.execute(
        "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by)
         VALUES ('note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'Cell biology', 'cell-biology', ?1, 'human', ?2, ?2, 'user')",
        params![
            "# Cell biology\n\nMitochondria are the organelles that produce most of the cell's ATP.\n\
             The **ribosome** builds proteins from amino acids.\n\
             Is the nucleus important?\n\
             A cell membrane is a thin layer of lipids and proteins that surrounds the cytoplasm, controls what enters and leaves the cell, keeps the inside chemically different from the outside world, and carries receptors that receive signals from other cells.\n",
            T0
        ],
    )
    .unwrap();
    "note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD".into()
}

#[test]
fn cards_from_a_note_are_inert_proposals_with_verbatim_quotes() {
    // 15 tests 10, 11, 13
    let (_d, db) = open();
    let c = db.writer();
    let note = setup_note_source(&c);
    let e = env(T0);
    let made =
        suggest::make_cards(&c, &e, &format!("note:{note}"), "Bio", 10, false, None).unwrap();
    assert!(made.proposals.len() >= 3, "{made:?}");
    let body: String = c
        .query_row("SELECT body_md FROM notes WHERE id = ?1", [&note], |r| {
            r.get(0)
        })
        .unwrap();
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace("**", "")
    };
    for id in &made.proposals {
        let (quote, accepted, cards): (String, Option<i64>, i64) = c
            .query_row(
                "SELECT quote, accepted_at, (SELECT count(*) FROM cards WHERE card_note_id = n.id) FROM card_notes n WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(
            norm(&body).contains(&norm(&quote)),
            "quote {quote:?} is verbatim"
        );
        assert!(accepted.is_none());
        assert_eq!(cards, 0, "no cards before acceptance");
    }
    // nothing is due, nothing studied (test 13)
    let deck = store::deck_by_name(&c, "Bio").unwrap().unwrap();
    assert_eq!(store::counts(&c, &e, &deck).unwrap().total, 0);
    assert!(store::next_card(&c, &e, &deck).unwrap().is_none());
    assert_eq!(search::find_cards(&c, &e, "").unwrap().len(), 0);
    // the long answer was shortened (≤ 25 words); the yes/no line made nothing
    let open = suggest::proposals(&c, 50).unwrap();
    let membrane = open
        .iter()
        .find(|p| p["front"].as_str().unwrap().contains("cell membrane"))
        .expect("membrane card");
    assert!(
        membrane["back"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .count()
            <= 25
    );
    assert!(open
        .iter()
        .all(|p| !p["front"].as_str().unwrap().starts_with("Is ")));
    assert!(open
        .iter()
        .any(|p| p["note_type"] == "cloze" && p["front"].as_str().unwrap().contains("[...]")));
    // accept one: it gets cards and becomes studyable as new
    let id = made.proposals[0].clone();
    let cards = store::accept(&c, &id, T0).unwrap();
    assert_ne!(cards.len(), 0);
    assert_eq!(
        store::counts(&c, &e, &deck).unwrap().new,
        i64::try_from(cards.len()).unwrap()
    );
    // the same evidence is not proposed twice
    let again =
        suggest::make_cards(&c, &e, &format!("note:{note}"), "Bio", 10, false, None).unwrap();
    assert_eq!(again.proposals.len(), 0);
    assert!(again.seen_before >= made.proposals.len());
}

#[test]
fn quality_rules_drop_yes_no_and_long_answers() {
    // 15 test 11
    let src = "Mitochondria produce ATP. Bern is the capital of Switzerland.";
    let yes_no = suggest::Candidate {
        note_type: "basic".into(),
        fields: vec!["Do mitochondria produce ATP?".into(), "Yes".into()],
        quote: "Mitochondria produce ATP.".into(),
    };
    assert_eq!(
        suggest::check(&yes_no, src).unwrap_err().rule,
        "yes_no_question"
    );
    let long = suggest::Candidate {
        note_type: "basic".into(),
        fields: vec![
            "What do mitochondria do?".into(),
            "They produce ATP in a long chain of reactions that need oxygen and many enzymes and a membrane and a gradient and several more steps that go on and on".into(),
        ],
        quote: "Mitochondria produce ATP.".into(),
    };
    assert_eq!(
        suggest::check(&long, src).unwrap_err().rule,
        "answer_too_long"
    );
    let shortened = suggest::Candidate {
        note_type: "basic".into(),
        fields: vec![
            "What do mitochondria make?".into(),
            "ATP for the whole cell, which then powers transport, synthesis, movement and many more processes that a living cell has to keep running all day long".into(),
        ],
        quote: "Mitochondria produce ATP.".into(),
    };
    let ok = suggest::check(&shortened, src).unwrap();
    assert_eq!(ok.card.fields[1], "ATP for the whole cell");
    let invented = suggest::Candidate {
        note_type: "basic".into(),
        fields: vec!["What is the capital of France?".into(), "Paris".into()],
        quote: "Paris is the capital of France.".into(),
    };
    assert_eq!(
        suggest::check(&invented, src).unwrap_err().rule,
        "quote_not_in_source"
    );
    let leak = suggest::Candidate {
        note_type: "basic".into(),
        fields: vec![
            "What is the capital Bern of Switzerland?".into(),
            "Bern".into(),
        ],
        quote: "Bern is the capital of Switzerland.".into(),
    };
    // "Bern" has 4 letters and stands in the question
    assert_eq!(
        suggest::check(&leak, src).unwrap_err().rule,
        "question_gives_answer_away"
    );
}

#[test]
fn a_near_duplicate_becomes_a_merge_proposal() {
    // 15 test 12
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Bio", T0).unwrap();
    // a near duplicate (not the very same card): the existing note words it a little differently
    let (existing, _) = basic(
        &c,
        &deck,
        "What are Mitochondria?",
        "the organelles that make most of the cell's ATP",
    );
    let note = setup_note_source(&c);
    let made = suggest::make_cards(
        &c,
        &env(T0),
        &format!("note:{note}"),
        "Bio",
        10,
        false,
        None,
    )
    .unwrap();
    assert_eq!(made.merges.len(), 1, "{made:?}");
    let (dup, sim): (Option<String>, f64) = c
        .query_row(
            "SELECT duplicate_of, similarity FROM card_notes WHERE id = ?1",
            [&made.merges[0]],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(dup.as_deref(), Some(existing.as_str()));
    assert!(sim > 0.92);
    // with a local embedder the similarity is the embedding cosine
    let fake = cortex_core::embed::FakeEmbedder::new("test-embed", 256);
    let s = suggest::similarity(
        "What are Mitochondria? organelles ATP",
        "What are mitochondria? organelles ATP",
        Some(&fake),
    );
    assert!(s > 0.99);
    // merging closes the proposal and keeps the existing note
    let target = store::merge_into(&c, &made.merges[0], T0).unwrap();
    assert_eq!(target, existing);
    let open: i64 = c
        .query_row(
            "SELECT count(*) FROM card_notes WHERE id = ?1 AND rejected_at IS NOT NULL",
            [&made.merges[0]],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open, 1);
}

#[test]
fn the_very_same_card_is_not_offered_again() {
    // critic 8A round 2 G5 (D-090): a candidate that is the same card as one the record holds
    // (similarity ≥ 0.995, shown as "duplicate · 100 %") is not offered, not even as a merge
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Bio", T0).unwrap();
    basic(
        &c,
        &deck,
        "What are Mitochondria?",
        "the organelles that produce most of the cell's ATP",
    );
    let note = setup_note_source(&c);
    let made = suggest::make_cards(
        &c,
        &env(T0),
        &format!("note:{note}"),
        "Bio",
        10,
        false,
        None,
    )
    .unwrap();
    assert_eq!(made.already_cards, 1, "{made:?}");
    assert!(made.merges.is_empty(), "{made:?}");
    for p in suggest::proposals(&c, 50).unwrap() {
        assert!(
            p["similarity"].as_f64().unwrap_or(0.0) < 0.995,
            "a 100 % duplicate is offered: {p}"
        );
    }
}

#[test]
fn rules_cards_from_talk_are_full_sentences_or_nothing() {
    // critic 8A round 2 G2/L6/S1 (D-090): the record's own bad examples make no card; what is made
    // asks about a content phrase inside its full source sentence
    let (_d, db) = open();
    let c = db.writer();
    let rec = demo_record(
        &c,
        "Two points are open. Nothing is thrown away; both versions stay in the note's history. \
         Ninety days is too long for phones with little space. Staying is cheaper this month. \
         Agreed. Attachments wait until notes are stable. Monthly first is clearer for people who only want to try it. \
         The installer is 148 MB, and most of it is the browser engine that comes with Electron.",
    );
    let made = suggest::make_cards(
        &c,
        &env(T0),
        &format!("record:{rec}"),
        "Atlas",
        10,
        true,
        None,
    )
    .unwrap();
    let open = suggest::proposals(&c, 50).unwrap();
    assert_eq!(made.proposals.len(), open.len());
    for p in &open {
        let front = p["front"].as_str().unwrap();
        for bad in [
            "What is Nothing",
            "What are Two points",
            "What is Ninety days",
            "What is Staying",
            "What is Monthly first",
            "What are Attachments",
            "{{c1::",
        ] {
            assert!(!front.contains(bad), "junk card {front}");
        }
    }
    // the one good sentence makes one gap card over "148 MB", in its full sentence
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0]["note_type"], "cloze");
    let front = open[0]["front"].as_str().unwrap();
    assert!(front.starts_with("The installer is "), "{front}");
    assert!(front.contains("[...]"), "{front}");
    assert!(!front.contains("148 MB"), "{front}");
    assert!(open[0]["back"].as_str().unwrap().contains("148 MB"));
}

#[test]
fn lessons_need_the_switch_and_entities_give_definitions() {
    let (_d, db) = open();
    let c = db.writer();
    c.execute(
        "INSERT INTO lessons(id, title, rule, applies_when, severity, confidence, created_at, updated_at, created_by)
         VALUES ('les_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'Ask before long renders', 'Ask before starting a render longer than ten minutes.',
                 'A render will take a long time', 'high', 0.9, ?1, ?1, 'ai')",
        [T0],
    )
    .unwrap();
    let e = env(T0);
    assert!(suggest::make_cards(
        &c,
        &e,
        "les_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD",
        "Lessons",
        3,
        false,
        None
    )
    .is_err());
    cortex_core::db::set_setting(&c, cortex_core::learn::LESSONS_SETTING, &json!(true), T0)
        .unwrap();
    let made = suggest::make_cards(
        &c,
        &e,
        "les_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD",
        "Lessons",
        3,
        false,
        None,
    )
    .unwrap();
    assert_eq!(made.proposals.len(), 1);
    let nt: String = c
        .query_row(
            "SELECT note_type_id FROM card_notes WHERE id = ?1",
            [&made.proposals[0]],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(nt, "lesson");
}

#[test]
fn model_way_goes_through_the_same_checks() {
    use cortex_core::llm::{FakeProvider, Llm, Route};
    let (_d, db) = open();
    let c = db.writer();
    // one record to make cards from
    let clock = cortex_core::clock::TestClock::new(T0, 0);
    let rec = demo_record(&c, "Photosynthesis turns light into chemical energy. Chlorophyll absorbs mostly red and blue light.");
    cortex_core::db::set_setting(&c, "memory.mode", &json!("local"), T0).unwrap();
    cortex_core::llm::budget::Account::create(
        &c,
        "ollama",
        cortex_core::llm::budget::Billing::FreeLocal,
        None,
        T0,
    )
    .unwrap();
    let fake = FakeProvider::local("ollama", "llama-test");
    fake.push_text(
        &json!({"cards": [
            {"type": "basic", "front": "What does chlorophyll absorb?", "back": "mostly red and blue light", "quote": "Chlorophyll absorbs mostly red and blue light."},
            {"type": "basic", "front": "Is photosynthesis important?", "back": "yes", "quote": "Photosynthesis turns light into chemical energy."},
            {"type": "basic", "front": "What is the speed of light?", "back": "300,000 km/s", "quote": "Light is fast."}
        ]}).to_string(),
        100,
        50,
    );
    struct NoNap;
    impl cortex_core::llm::call::Sleeper for NoNap {
        fn sleep_ms(&self, _: u64) {}
    }
    struct Half;
    impl cortex_core::llm::call::Jitter for Half {
        fn unit(&self) -> f64 {
            0.5
        }
    }
    struct Words;
    impl cortex_core::ingest::chunk::Tokens for Words {
        fn count(&self, t: &str) -> usize {
            t.split_whitespace().count()
        }
    }
    let llm = Llm {
        conn: &c,
        clock: &clock,
        tok: &Words,
        sleeper: &NoNap,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = Route {
        provider: &fake,
        escalate: None,
        local_available: true,
    };
    let made = suggest::make_cards_with_model(
        &c,
        &llm,
        &route,
        &env(T0),
        &format!("record:{rec}"),
        "Plants",
        5,
    )
    .unwrap();
    assert_eq!(made.proposals.len(), 1, "{made:?}");
    let rules: Vec<&str> = made.dropped.iter().map(|d| d.rule).collect();
    assert!(rules.contains(&"yes_no_question"));
    assert!(rules.contains(&"quote_not_in_source"));
}

/// One sealed record, written the way imports write them.
fn demo_record(c: &Connection, text: &str) -> String {
    use cortex_core::ledger::Ledger;
    use cortex_core::record::{self, NewRecord};
    let clock = cortex_core::clock::TestClock::new(T0, 1_000);
    let l = Ledger::with_tz("UTC", &clock).unwrap();
    l.ensure_genesis(c, "dev_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", None)
        .unwrap();
    let l = Ledger::load(c, &clock).unwrap();
    let src = record::ensure_source(c, "quick_capture", "Quick capture", None, T0).unwrap();
    let r = NewRecord {
        source_id: src,
        source_kind: "quick_capture".into(),
        dedupe_key: cortex_core::ids::new_id("tst"),
        speaker: "user".into(),
        author: "human".into(),
        text: text.into(),
        text_for_fp: text.into(),
        live: true,
        meta: serde_json::json!({}),
        ..NewRecord::default()
    };
    record::write_record(c, &l, &r).unwrap().0
}

/// Reviews from a "true" FSRS model, with recall drawn from its retrievability.
fn simulate(c: &Connection, deck: &str, truth: &Params, cards: usize) -> usize {
    let mut seed: u64 = 42;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut n = 0;
    for i in 0..cards {
        let (_, ids) = basic(c, deck, &format!("s{i}"), &format!("t{i}"));
        let mut t = T0 - 400 * 86_400_000;
        let mut m = None;
        let mut before = "new";
        for _ in 0..8 {
            let gap = m.map_or(0.0, |mm: cortex_core::learn::fsrs::Memory| {
                (mm.stability * 0.9).round().max(1.0)
            });
            t += gap as i64 * 86_400_000;
            let g = match m {
                None => {
                    if rnd() < 0.3 {
                        Rating::Again
                    } else {
                        Rating::Good
                    }
                }
                Some(mm) => {
                    if rnd() < truth.retrievability(gap, mm.stability) {
                        Rating::Good
                    } else {
                        Rating::Again
                    }
                }
            };
            m = Some(truth.next(m, gap, g));
            c.execute(
                "INSERT INTO reviews(id, card_id, rating, reviewed_at, state_before, kind) VALUES (?1, ?2, ?3, ?4, ?5, 'scheduled')",
                params![cortex_core::ids::new_id("rev"), ids[0], g as i64, t, before],
            )
            .unwrap();
            before = "review";
            n += 1;
        }
    }
    n
}

#[test]
fn optimiser_from_1000_reviews_changes_params_and_reports_before_after() {
    // 15 test 6
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Opt", T0).unwrap();
    let e = env(T0);
    // below 1,000 reviews it refuses
    let mut truth = Params::default();
    truth.w[0] = 1.0;
    truth.w[2] = 6.0;
    truth.w[8] = 2.4;
    simulate(&c, &deck, &truth, 50);
    assert!(optimize::optimize(&c, &e, &deck).is_err());
    let n = simulate(&c, &deck, &truth, 150);
    assert!(n + 400 >= 1000);
    let fit = optimize::optimize(&c, &e, &deck).unwrap();
    assert!(fit.reviews >= 1000);
    assert!(fit.kept, "{fit:?}");
    assert!(fit.log_loss_after < fit.log_loss_before, "{fit:?}");
    assert_ne!(fit.params, Params::default().w);
    let (before, after, count): (f64, f64, i64) = c
        .query_row(
            "SELECT metric_before, metric_after, review_count FROM fsrs_params WHERE deck_id = ?1",
            [&deck],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!(after < before);
    assert_eq!(count, i64::try_from(fit.reviews).unwrap());
    assert_eq!(
        store::scheduler_for(&c, &deck).unwrap().params.w,
        fit.params
    );
}

#[test]
fn statistics_match_reference_queries_and_forgetting_map() {
    // 15 tests 15, 24 (numbers; the page shows the same in every motion mode)
    let (_d, db) = open();
    let c = db.writer();
    let deck = store::create_deck(&c, "Bio", T0).unwrap();
    let rec = demo_record(&c, "Mitochondria produce ATP for the cell.");
    let mut ids = Vec::new();
    for i in 0..20 {
        let (n, cards) = basic(&c, &deck, &format!("q{i}"), &format!("a{i}"));
        if i < 5 {
            c.execute(
                "UPDATE card_notes SET source_type = 'record', source_id = ?2 WHERE id = ?1",
                params![n, rec],
            )
            .unwrap();
        }
        ids.push(cards[0].clone());
    }
    let mut now = T0;
    for (i, id) in ids.iter().enumerate() {
        let g = if i % 4 == 0 {
            Rating::Again
        } else {
            Rating::Good
        };
        store::answer(&c, &env(now), id, Rating::Good, Some(3000), false).unwrap();
        store::answer(&c, &env(now + 600_000), id, Rating::Good, Some(2000), false).unwrap();
        now += 1000;
        let later = env(T0 + 3 * 86_400_000);
        store::answer(&c, &later, id, g, Some(5000), false).unwrap();
    }
    let e = env(T0 + 3 * 86_400_000 + 3_600_000);
    let s = stats::stats(&c, &e, 30).unwrap();
    let (n, ok): (i64, i64) = c
        .query_row(
            "SELECT count(*), sum(rating > 1) FROM reviews WHERE kind = 'scheduled' AND state_before = 'review'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(s.reviews, n);
    assert!((s.retention.unwrap() - ok as f64 / n as f64).abs() < 1e-12);
    assert_eq!(s.today.studied, 20);
    assert_eq!(s.today.seconds, 100);
    let total_due: i64 = s.forecast.iter().sum();
    let ref_due: i64 = c
        .query_row(
            "SELECT count(*) FROM cards WHERE state = 'review' AND suspended = 0 AND due_at < ?1",
            [e.days.start_of(e.today() + 30)],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total_due, ref_due);
    assert!(
        s.text.starts_with("You remember 75 % of what you review."),
        "{}",
        s.text
    );
    assert_eq!(s.streak, 1, "answers today, none yesterday");
    // forgetting map: the record's point carries the mean stability of its five cards
    let pts = stats::point_stability(&c, &e).unwrap();
    assert_eq!(pts.len(), 1);
    let (mean_s,): (f64,) = c
        .query_row(
            "SELECT avg(c.stability) FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.source_type = 'record' AND n.source_id = ?1",
            [&rec],
            |r| Ok((r.get(0)?,)),
        )
        .unwrap();
    assert!((pts[0].stability - mean_s).abs() < 1e-9);
    assert_eq!(pts[0].cards, 5);
    assert!(pts[0].retrievability > 0.0 && pts[0].retrievability <= 1.0);
}

// ---------------------------------------------------------------- Anki packages

/// A schema-11 collection built by hand the way Anki stores it: `n` cards in two decks, a review
/// history, two media files; Anki's view of what is due today is returned with it.
fn hand_built_apkg(dir: &std::path::Path, n: usize, now: i64) -> (Vec<u8>, i64, usize) {
    let path = dir.join("hand.anki2");
    let a = Connection::open(&path).unwrap();
    a.execute_batch(apkg::SCHEMA_11).unwrap();
    let crt = (now / 1000) - 400 * 86_400; // created 400 days ago
    let today = (now / 1000 - crt) / 86_400;
    let models = json!({
        "1342697561419": {"id": 1342697561419i64, "name": "Basic", "type": 0, "sortf": 0, "css": ".card{}",
          "flds": [{"name": "Front", "ord": 0}, {"name": "Back", "ord": 1}],
          "tmpls": [{"name": "Card 1", "ord": 0, "qfmt": "{{Front}}", "afmt": "{{FrontSide}}<hr id=answer>{{Back}}"}]},
        "1342697561420": {"id": 1342697561420i64, "name": "Cloze", "type": 1, "sortf": 0, "css": ".card{}",
          "flds": [{"name": "Text", "ord": 0}, {"name": "Back Extra", "ord": 1}],
          "tmpls": [{"name": "Cloze", "ord": 0, "qfmt": "{{cloze:Text}}", "afmt": "{{cloze:Text}}<br>{{Back Extra}}"}]}
    });
    let decks = json!({
        "1": {"id": 1, "name": "Default", "conf": 1, "dyn": 0},
        "1500000000001": {"id": 1500000000001i64, "name": "Med::Anatomy", "conf": 1, "dyn": 0},
        "1500000000002": {"id": 1500000000002i64, "name": "Med::Pharma", "conf": 1, "dyn": 0}
    });
    let dconf = json!({"1": {"id": 1, "name": "Default", "new": {"delays": [1, 10], "ints": [1, 4, 0], "initialFactor": 2500, "perDay": 20},
        "rev": {"perDay": 100000, "ease4": 1.3, "ivlFct": 1, "maxIvl": 36500, "hardFactor": 1.2},
        "lapse": {"delays": [10], "mult": 0, "minInt": 1, "leechFails": 8, "leechAction": 1}}});
    a.execute(
        "INSERT INTO col VALUES (1, ?1, ?2, ?2, 11, 0, 0, 0, '{}', ?3, ?4, ?5, '{}')",
        params![
            crt,
            now,
            models.to_string(),
            decks.to_string(),
            dconf.to_string()
        ],
    )
    .unwrap();
    let mut due_today = 0i64;
    let mut revs = 0usize;
    let tx = a.unchecked_transaction().unwrap();
    for i in 0..n {
        let nid = 1_600_000_000_000i64 + i as i64;
        let cid = 1_700_000_000_000i64 + i as i64;
        let cloze = i % 10 == 0;
        let (mid, flds) = if cloze {
            (
                1342697561420i64,
                format!("The {{{{c1::item {i}}}}} is here\u{1f}"),
            )
        } else if i % 7 == 0 {
            (
                1342697561419,
                format!("<img src=\"pic{}.png\"> front {i}\u{1f}back {i}", i % 2),
            )
        } else {
            (1342697561419, format!("front {i}\u{1f}back {i}"))
        };
        tx.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, -1, ' med ', ?5, ?6, 0, 0, '')",
            params![
                nid,
                format!("g{i:08}"),
                mid,
                now / 1000,
                flds,
                format!("front {i}")
            ],
        )
        .unwrap();
        let did = if i % 2 == 0 {
            1500000000001i64
        } else {
            1500000000002
        };
        // a mix: 40 % new, 50 % review spread from 30 days overdue to 60 days ahead, 10 % learning
        let (ty, queue, due, ivl) = match i % 10 {
            0..=3 => (0, 0, i as i64, 0),
            4..=8 => {
                let off = (i as i64 * 7) % 91 - 30;
                (2, 2, today + off, 5 + (i as i64 % 40))
            }
            _ => (1, 1, now / 1000 + (i as i64 % 3 - 1) * 3600, 0),
        };
        let queue = if i % 97 == 0 && ty == 2 { -1 } else { queue };
        tx.execute(
            "INSERT INTO cards VALUES (?1, ?2, ?3, 0, ?4, -1, ?5, ?6, ?7, ?8, 2500, 3, 0, 1001, 0, 0, 0, '')",
            params![cid, nid, did, now / 1000, ty, queue, due, ivl],
        )
        .unwrap();
        // Anki's due today: review queue with due ≤ today, learning due within 20 min
        if (queue == 2 && due <= today) || (queue == 1 && due <= now / 1000 + 1200) {
            due_today += 1;
        }
        if ty != 0 {
            for k in 0..3i64 {
                let at = now - (40 - k * 10) * 86_400_000 - i as i64;
                tx.execute(
                    "INSERT INTO revlog VALUES (?1, ?2, -1, ?3, ?4, 0, 2500, 6000, ?5)",
                    params![
                        at,
                        cid,
                        if k == 1 { 1 } else { 3 },
                        k * 3,
                        if k == 0 { 0 } else { 1 }
                    ],
                )
                .unwrap();
                revs += 1;
            }
        }
    }
    tx.commit().unwrap();
    drop(a);
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    z.start_file("collection.anki2", o).unwrap();
    z.write_all(&std::fs::read(&path).unwrap()).unwrap();
    z.start_file("0", o).unwrap();
    z.write_all(b"\x89PNG fake zero").unwrap();
    z.start_file("1", o).unwrap();
    z.write_all(b"\x89PNG fake one").unwrap();
    z.start_file("media", o).unwrap();
    z.write_all(br#"{"0": "pic0.png", "1": "pic1.png"}"#)
        .unwrap();
    (z.finish().unwrap().into_inner(), due_today, revs)
}

#[test]
fn apkg_with_5000_cards_media_and_history_imports_exactly() {
    // 15 test 1
    let (dir, db) = open();
    let c = db.writer();
    let now = T0;
    let (bytes, anki_due, revs) = hand_built_apkg(dir.path(), 5000, now);
    let e = env(now);
    let got = apkg::import(&c, &e, &bytes, "med.apkg", &dir.path().join("tmp")).unwrap();
    assert_eq!(got.notes, 5000);
    assert_eq!(got.cards, 5000);
    assert_eq!(got.reviews, revs);
    assert_eq!(got.media, 2);
    let cards: i64 = c
        .query_row("SELECT count(*) FROM cards", [], |r| r.get(0))
        .unwrap();
    let reviews: i64 = c
        .query_row("SELECT count(*) FROM reviews", [], |r| r.get(0))
        .unwrap();
    assert_eq!((cards, reviews), (5000, i64::try_from(revs).unwrap()));
    assert_eq!(cortex_core::learn::media::count(&c).unwrap(), 2);
    // due today as Anki counts it, ±1 %
    let ours = i64::try_from(
        search::find_cards(&c, &e, "is:due -is:suspended")
            .unwrap()
            .len(),
    )
    .unwrap();
    let diff = (ours - anki_due).abs() as f64 / anki_due as f64;
    assert!(diff <= 0.01, "ours {ours}, Anki {anki_due}");
    // decks and the media inline on the card
    assert!(store::deck_by_name(&c, "Med::Anatomy").unwrap().is_some());
    let with_img = search::find_cards(&c, &e, "pic0.png").unwrap();
    assert_ne!(with_img.len(), 0);
    let r = store::render(&c, &e, &with_img[0]).unwrap();
    assert!(r.question.contains("data:image/png;base64,"));
    // memory states were rebuilt from the history for every studied card
    let missing: i64 = c
        .query_row(
            "SELECT count(*) FROM cards WHERE state <> 'new' AND stability IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(missing, 0);
    // importing again adds nothing (same notes by guid)
    let again = apkg::import(&c, &e, &bytes, "med.apkg", &dir.path().join("tmp")).unwrap();
    assert_eq!((again.notes, again.duplicates), (0, 5000));
}

// ---- the newest Anki package (`collection.anki21b`, schema 18, zstd): critic 8A L3

fn pb_varint(out: &mut Vec<u8>, mut x: u64) {
    loop {
        let b = (x & 0x7f) as u8;
        x >>= 7;
        if x == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}
fn pb_int(out: &mut Vec<u8>, n: u64, x: u64) {
    pb_varint(out, n << 3);
    pb_varint(out, x);
}
fn pb_bytes(out: &mut Vec<u8>, n: u64, b: &[u8]) {
    pb_varint(out, (n << 3) | 2);
    pb_varint(out, b.len() as u64);
    out.extend_from_slice(b);
}
fn pb_floats(out: &mut Vec<u8>, n: u64, xs: &[f32]) {
    let b: Vec<u8> = xs.iter().flat_map(|x| x.to_le_bytes()).collect();
    pb_bytes(out, n, &b);
}

/// The hand-built schema-11 collection moved into schema 18 as Anki 2.1.50+ stores it (note
/// types, fields, templates, decks and options in their own tables with protobuf configs, the
/// JSON columns of `col` empty), compressed with zstd as `collection.anki21b`, beside the stub
/// `collection.anki2`, a protobuf media list and zstd-compressed media files.
fn hand_built_anki21b(dir: &std::path::Path, n: usize, now: i64) -> (Vec<u8>, i64, usize) {
    let (old, due, revs) = hand_built_apkg(dir, n, now);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(old)).unwrap();
    let path = dir.join("newest.anki2");
    {
        let mut e = z.by_name("collection.anki2").unwrap();
        let mut f = std::fs::File::create(&path).unwrap();
        std::io::copy(&mut e, &mut f).unwrap();
    }
    let a = Connection::open(&path).unwrap();
    a.create_collation("unicase", |x, y| x.to_lowercase().cmp(&y.to_lowercase()))
        .unwrap();
    let (models, decks): (String, String) = a
        .query_row("SELECT models, decks FROM col", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    a.execute_batch(
        "CREATE TABLE notetypes (id integer not null primary key, name text not null collate unicase,
           mtime_secs integer not null, usn integer not null, config blob not null);
         CREATE TABLE fields (ntid integer not null, ord integer not null, name text not null collate unicase,
           config blob not null, primary key (ntid, ord)) without rowid;
         CREATE TABLE templates (ntid integer not null, ord integer not null, name text not null collate unicase,
           mtime_secs integer not null, usn integer not null, config blob not null, primary key (ntid, ord)) without rowid;
         CREATE TABLE decks (id integer primary key not null, name text not null collate unicase,
           mtime_secs integer not null, usn integer not null, common blob not null, kind blob not null);
         CREATE TABLE deck_config (id integer primary key not null, name text not null collate unicase,
           mtime_secs integer not null, usn integer not null, config blob not null);
         CREATE UNIQUE INDEX idx_decks_name ON decks (name);
         UPDATE col SET ver = 18, models = '', decks = '', dconf = '';",
    )
    .unwrap();
    let models: serde_json::Value = serde_json::from_str(&models).unwrap();
    for m in models.as_object().unwrap().values() {
        let mut cfg = Vec::new();
        pb_int(&mut cfg, 1, m["type"].as_u64().unwrap());
        pb_bytes(&mut cfg, 3, m["css"].as_str().unwrap().as_bytes());
        a.execute(
            "INSERT INTO notetypes VALUES (?1, ?2, 0, 0, ?3)",
            params![m["id"].as_i64().unwrap(), m["name"].as_str().unwrap(), cfg],
        )
        .unwrap();
        for (i, f) in m["flds"].as_array().unwrap().iter().enumerate() {
            a.execute(
                "INSERT INTO fields VALUES (?1, ?2, ?3, x'')",
                params![
                    m["id"].as_i64().unwrap(),
                    i as i64,
                    f["name"].as_str().unwrap()
                ],
            )
            .unwrap();
        }
        for (i, t) in m["tmpls"].as_array().unwrap().iter().enumerate() {
            let mut cfg = Vec::new();
            pb_bytes(&mut cfg, 1, t["qfmt"].as_str().unwrap().as_bytes());
            pb_bytes(&mut cfg, 2, t["afmt"].as_str().unwrap().as_bytes());
            a.execute(
                "INSERT INTO templates VALUES (?1, ?2, ?3, 0, 0, ?4)",
                params![
                    m["id"].as_i64().unwrap(),
                    i as i64,
                    t["name"].as_str().unwrap(),
                    cfg
                ],
            )
            .unwrap();
        }
    }
    let decks: serde_json::Value = serde_json::from_str(&decks).unwrap();
    for d in decks.as_object().unwrap().values() {
        let mut normal = Vec::new();
        pb_int(&mut normal, 1, 1);
        let mut kind = Vec::new();
        pb_bytes(&mut kind, 1, &normal);
        a.execute(
            "INSERT INTO decks VALUES (?1, ?2, 0, 0, x'', ?3)",
            params![
                d["id"].as_i64().unwrap(),
                d["name"].as_str().unwrap().replace("::", "\u{1f}"),
                kind
            ],
        )
        .unwrap();
    }
    let mut conf = Vec::new();
    pb_floats(&mut conf, 1, &[2.0, 15.0]);
    pb_floats(&mut conf, 2, &[12.0]);
    pb_int(&mut conf, 9, 33);
    pb_int(&mut conf, 10, 400);
    a.execute(
        "INSERT INTO deck_config VALUES (1, 'Default', 0, 0, ?1)",
        params![conf],
    )
    .unwrap();
    drop(a);
    let zst = |b: &[u8]| zstd::stream::encode_all(b, 3).unwrap();
    let mut media = Vec::new();
    for name in ["pic0.png", "pic1.png"] {
        let mut e = Vec::new();
        pb_bytes(&mut e, 1, name.as_bytes());
        pb_int(&mut e, 2, 14);
        pb_bytes(&mut media, 1, &e);
    }
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    out.start_file("collection.anki2", o).unwrap();
    out.write_all(b"stub: please update to the latest Anki version")
        .unwrap();
    out.start_file("collection.anki21b", o).unwrap();
    out.write_all(&zst(&std::fs::read(&path).unwrap())).unwrap();
    out.start_file("meta", o).unwrap();
    out.write_all(&[0x08, 0x03]).unwrap(); // PackageMetadata { version: LATEST }
    out.start_file("media", o).unwrap();
    out.write_all(&zst(&media)).unwrap();
    out.start_file("0", o).unwrap();
    out.write_all(&zst(b"\x89PNG fake zero")).unwrap();
    out.start_file("1", o).unwrap();
    out.write_all(&zst(b"\x89PNG fake one")).unwrap();
    (out.finish().unwrap().into_inner(), due, revs)
}

#[test]
fn anki21b_package_of_current_anki_imports_like_the_older_one() {
    let (dir, db) = open();
    let c = db.writer();
    let now = T0;
    let (bytes, anki_due, revs) = hand_built_anki21b(dir.path(), 500, now);
    let e = env(now);
    let got = apkg::import(&c, &e, &bytes, "current.apkg", &dir.path().join("tmp")).unwrap();
    assert_eq!(
        (got.notes, got.cards, got.reviews, got.media),
        (500, 500, revs, 2)
    );
    // the decks by their schema-18 names, the options from the protobuf config
    let deck = store::deck_by_name(&c, "Med::Anatomy").unwrap().unwrap();
    let cfg = store::deck_config(&c, &deck).unwrap();
    assert_eq!(cfg.learn_steps, vec![2.0, 15.0]);
    assert_eq!(cfg.relearn_steps, vec![12.0]);
    assert_eq!((cfg.new_per_day, cfg.reviews_per_day), (33, 400));
    // cloze templates came through the template config, media unpacked from zstd
    let cloze = search::find_cards(&c, &e, "\"item 10\"").unwrap();
    let r = store::render(&c, &e, &cloze[0]).unwrap();
    assert!(
        r.question.contains("[...]") || r.question.contains("[…]"),
        "{}",
        r.question
    );
    let with_img = search::find_cards(&c, &e, "pic0.png").unwrap();
    let r = store::render(&c, &e, &with_img[0]).unwrap();
    assert!(r.question.contains("data:image/png;base64,"));
    assert_eq!(
        cortex_core::learn::media::get(&c, "pic1.png")
            .unwrap()
            .unwrap(),
        b"\x89PNG fake one"
    );
    // due today as Anki counts it, ±1 %
    let ours = i64::try_from(
        search::find_cards(&c, &e, "is:due -is:suspended")
            .unwrap()
            .len(),
    )
    .unwrap();
    assert!(
        (ours - anki_due).abs() as f64 / anki_due as f64 <= 0.01,
        "ours {ours}, Anki {anki_due}"
    );
}

#[test]
fn apkg_round_trip_by_our_exporter() {
    // our .apkg back into a fresh record: notes, cards, schedule, reviews and media (test 2 prep)
    let (dir, db) = open();
    let c = db.writer();
    let e = env(T0);
    let deck = store::create_deck(&c, "Lang::German", T0).unwrap();
    cortex_core::learn::media::put(&c, "haus.png", b"\x89PNG house", T0).unwrap();
    let (_, a) = basic(&c, &deck, "<img src=\"haus.png\"> Haus", "house");
    let (_, b) = store::add_note(
        &c,
        &NewNote {
            note_type: "cloze".into(),
            deck_id: deck.clone(),
            fields: vec!["{{c1::Der}} Hund".into(), String::new()],
            created_by: "user".into(),
            ..NewNote::default()
        },
        T0,
    )
    .unwrap();
    store::answer(&c, &e, &a[0], Rating::Easy, Some(2000), false).unwrap();
    store::answer(&c, &e, &b[0], Rating::Good, Some(1000), false).unwrap();
    let (bytes, ex) = apkg::export(&c, &e, &deck, &dir.path().join("tmp")).unwrap();
    assert_eq!((ex.notes, ex.cards, ex.reviews, ex.media), (2, 2, 2, 1));
    let (dir2, db2) = open();
    let c2 = db2.writer();
    let got = apkg::import(&c2, &e, &bytes, "german.apkg", &dir2.path().join("tmp")).unwrap();
    assert_eq!((got.notes, got.cards, got.reviews, got.media), (2, 2, 2, 1));
    let d2 = store::deck_by_name(&c2, "Lang::German").unwrap().unwrap();
    let cnt = store::counts(&c2, &e, &d2).unwrap();
    let cnt1 = store::counts(&c, &e, &deck).unwrap();
    assert_eq!(cnt, cnt1);
    let st: (String, f64) = c2
        .query_row(
            "SELECT c.state, c.interval_days FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.note_type_id = 'basic'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let orig = store::card(&c, &a[0]).unwrap().sched;
    assert_eq!(st, ("review".to_string(), orig.interval_days));
    // the package opens as Anki would read it: schema 11, a col row, notes with 0x1f fields
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut f = z.by_name("collection.anki2").unwrap();
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut buf).unwrap();
    let p = dir.path().join("check.anki2");
    std::fs::write(&p, buf).unwrap();
    let a2 = Connection::open(&p).unwrap();
    let ver: i64 = a2
        .query_row("SELECT ver FROM col", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, 11);
    let flds: String = a2
        .query_row("SELECT flds FROM notes WHERE flds LIKE '%Haus%'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(flds, "<img src=\"haus.png\"> Haus\u{1f}house");
    let ok: String = a2
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
}

#[test]
fn csv_import_with_mapping() {
    let (_d, db) = open();
    let c = db.writer();
    let text = "#separator:tab\n#deck:Words\n#tags:vocab\nFront\tBack\tTags\nHaus\thouse\tnoun\nlaufen\tto run\tverb\n\t\t\n";
    let r = csv::import(
        &c,
        &env(T0),
        text,
        "words.txt",
        &csv::Options {
            header: true,
            tags_column: Some(2),
            fields: Some(vec![Some(0), Some(1)]),
            ..csv::Options::default()
        },
    )
    .unwrap();
    assert_eq!(
        (r.notes, r.cards, r.skipped, r.separator.as_str()),
        (2, 2, 1, "\t")
    );
    let tags: String = c
        .query_row(
            "SELECT tags FROM card_notes WHERE fields_json LIKE '%laufen%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tags, "vocab verb");
}

#[test]
fn ankiconnect_answers_like_anki() {
    // 15 test 16
    let (_d, db) = open();
    let c = db.writer();
    let e = env(T0);
    let mut gui = Vec::new();
    let mut call = |action: &str, params: serde_json::Value| {
        ankiconnect::handle(
            &c,
            &e,
            &json!({"action": action, "version": 6, "params": params}),
            &mut gui,
        )
    };
    assert_eq!(
        call("version", json!({})),
        json!({"result": 6, "error": null})
    );
    let id = call("createDeck", json!({"deck": "Japanese::JLPT N5"}));
    assert!(id["result"].is_i64());
    assert_eq!(
        call("deckNames", json!({}))["result"],
        json!(["Japanese", "Japanese::JLPT N5"])
    );
    let note = call(
        "addNote",
        json!({"note": {"deckName": "Japanese::JLPT N5", "modelName": "Basic",
            "fields": {"Front": "犬", "Back": "dog"}, "tags": ["animal"]}}),
    );
    let nid = note["result"].as_i64().expect("note id");
    assert!(note["error"].is_null());
    let dup = call(
        "addNote",
        json!({"note": {"deckName": "Japanese::JLPT N5", "modelName": "Basic", "fields": {"Front": "犬", "Back": "dog"}}}),
    );
    assert_eq!(dup["error"], "cannot create note because it is a duplicate");
    let cards = call("findCards", json!({"query": "deck:Japanese"}))["result"].clone();
    assert_eq!(cards.as_array().unwrap().len(), 1);
    let notes = call("findNotes", json!({"query": "tag:animal"}))["result"].clone();
    assert_eq!(notes, json!([nid]));
    let info = call("cardsInfo", json!({"cards": cards}))["result"][0].clone();
    assert_eq!(info["deckName"], "Japanese::JLPT N5");
    assert_eq!(info["modelName"], "Basic");
    assert_eq!(info["fields"]["Front"]["value"], "犬");
    assert_eq!(info["note"], nid);
    assert_eq!(info["type"], 0);
    let ninfo = call("notesInfo", json!({"notes": [nid]}))["result"][0].clone();
    assert_eq!(ninfo["tags"], json!(["animal"]));
    assert_eq!(
        call("modelFieldNames", json!({"modelName": "Basic"}))["result"],
        json!(["Front", "Back"])
    );
    assert_eq!(call("suspend", json!({"cards": cards}))["result"], true);
    assert_eq!(
        call("areSuspended", json!({"cards": cards}))["result"],
        json!([true])
    );
    assert_eq!(
        call("guiBrowse", json!({"query": "deck:Japanese"}))["result"],
        cards
    );
    assert!(call("sync", json!({}))["error"].is_string());
    let multi = call(
        "multi",
        json!({"actions": [{"action": "version"}, {"action": "deckNames"}]}),
    );
    assert_eq!(multi["result"][0]["result"], 6);
    // an API key, once set, is required
    cortex_core::db::set_setting(&c, ankiconnect::KEY_SETTING, &json!("s3cret"), T0).unwrap();
    let mut g = Vec::new();
    let refused = ankiconnect::handle(
        &c,
        &e,
        &json!({"action": "deckNames", "version": 6}),
        &mut g,
    );
    assert_eq!(refused["error"], "valid api key must be provided");
    let ok = ankiconnect::handle(
        &c,
        &e,
        &json!({"action": "deckNames", "version": 6, "key": "s3cret"}),
        &mut g,
    );
    assert!(ok["error"].is_null());
    drop(call);
    assert_eq!(gui, vec![ankiconnect::Gui::Browse("deck:Japanese".into())]);
}
