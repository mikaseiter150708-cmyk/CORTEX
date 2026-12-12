//! Lab → Directions (08 §5.11, 05 §13): the list with filters and counts, one direction or dead end
//! with its original words, lifeline and outcomes, and what a person does — add a direction, record
//! an outcome (a new sealed entry, the idea stays as it is), remove what is no idea of theirs.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "tests"
)]

mod views_common;

use cortex_core::directions_view::{
    add, get, list, record_outcome, remove, update, DirectionPatch, Filter, NewDirection,
    NewOutcome,
};
use cortex_core::Error;
use serde_json::{json, Value};
use views_common::{world, World, T0};

fn filter(status: &str, kind: &str, project: Option<&str>, q: &str) -> Filter {
    Filter::new(
        Some(status.into()),
        Some(kind.into()),
        project.map(str::to_string),
        None,
        Some(q.into()),
        None,
    )
    .unwrap()
}

fn page(w: &World, f: &Filter) -> Value {
    list(&w.db.reader().unwrap(), f).unwrap()
}

fn statements(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["statement"].as_str().unwrap().to_string())
        .collect()
}

fn invalid(e: Error) -> String {
    match e {
        Error::Invalid(m) => m,
        other => panic!("expected an invalid-argument error, got {other}"),
    }
}

/// Lena's invented notes: three directions, two dead ends, two projects.
struct Lab {
    w: World,
    seat: String,
    canvas: String,
    survey: String,
    ort: String,
    atlas: String,
    recs: Vec<String>,
}

fn lab() -> Lab {
    let w = world();
    let (_, recs) = w.add(
        "c1",
        None,
        &[
            ("user", "Übrigens: was wäre, wenn der Preis pro Platz gilt?"),
            ("assistant", "Per seat makes the offer easier to compare."),
            ("user", "what if the notes come out as an Obsidian canvas?"),
            (
                "user",
                "I tried loading nomic-embed with ort, it crashes on Intel Macs",
            ),
            ("user", "I will send the survey next week"),
            ("user", "the survey won't get enough answers, dropped"),
        ],
    );
    let atlas = w.project("Atlas");
    let thesis = w.project("Thesis");
    // "was wäre, wenn der Preis pro Platz gilt?" starts at character 10 of the first record
    let seat = w.direction(
        "What if pricing were per seat?",
        "hypothesis",
        &recs[0],
        Some((10, 50)),
        None,
        Some(&atlas),
    );
    let canvas = w.direction(
        "Export notes directly as Obsidian canvas files.",
        "idea",
        &recs[2],
        None,
        None,
        Some(&atlas),
    );
    let survey = w.direction(
        "Send the survey for the thesis.",
        "plan",
        &recs[4],
        None,
        None,
        Some(&thesis),
    );
    let ort = w.dead_end(
        "Loading nomic-embed directly in Rust via ort",
        "ort crashes on Intel Macs.",
        &recs[3],
        None,
        Some(&atlas),
    );
    w.dead_end(
        "Survey for the thesis",
        "It won't get enough answers.",
        &recs[5],
        Some(&survey),
        Some(&thesis),
    );
    Lab {
        w,
        seat,
        canvas,
        survey,
        ort,
        atlas,
        recs,
    }
}

#[test]
fn an_empty_record_has_no_directions_and_no_dead_ends() {
    let w = world();
    let v = page(&w, &Filter::default());
    assert_eq!(v["directions"], json!([]));
    assert_eq!(v["dead_ends"], json!([]));
    assert_eq!(
        v["counts"],
        json!({"open": 0, "tested": 0, "held": 0, "failed": 0, "dropped": 0, "all": 0, "due": 0, "dead_ends": 0})
    );
    assert_eq!(v["projects"], json!([]));
}

#[test]
fn the_list_is_newest_first_with_counts_filters_and_search() {
    let l = lab();
    let v = page(&l.w, &Filter::default());
    assert_eq!(
        statements(&v, "directions"),
        [
            "Send the survey for the thesis.",
            "Export notes directly as Obsidian canvas files.",
            "What if pricing were per seat?"
        ]
    );
    assert_eq!(v["counts"]["open"], 3);
    assert_eq!(v["counts"]["all"], 3);
    assert_eq!(v["counts"]["dead_ends"], 2);
    let names: Vec<&str> = v["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Atlas", "Thesis"]);
    let seat = &v["directions"][2];
    assert_eq!(seat["id"], l.seat.as_str());
    assert_eq!(seat["kind"], "hypothesis");
    assert_eq!(seat["status"], "open");
    assert_eq!(seat["project"]["name"], "Atlas");
    assert_eq!(seat["space"], Value::Null);
    assert_eq!(seat["sources"], 1);
    assert_eq!(seat["attempts"], 0);
    assert_eq!(seat["by_person"], false);
    assert_eq!(seat["unconfirmed"], false);
    assert_eq!(
        seat["verified"], false,
        "an import: the date is only claimed"
    );
    assert_eq!(seat["lifeline"].as_array().unwrap().len(), 1);
    assert_eq!(seat["lifeline"][0]["what"], "raised");
    assert!(seat["first_claimed_at"].as_i64().unwrap() < seat["sealed_at"].as_i64().unwrap());
    // the dead end that ended the plan is a point on its lifeline
    let survey = &v["directions"][0];
    assert_eq!(survey["attempts"], 1);
    assert_eq!(survey["lifeline"][1]["what"], "dead_end");
    assert_eq!(
        survey["lifeline"][1]["note"],
        "It won't get enough answers."
    );
    let dead = &v["dead_ends"][0];
    assert_eq!(dead["statement"], "Survey for the thesis");
    assert_eq!(dead["reason"], "It won't get enough answers.");
    assert_eq!(dead["direction"]["id"], l.survey.as_str());
    assert_eq!(dead["kind"], "failed_attempt");

    // kind and status narrow the directions only; project and search narrow both columns
    let v = page(&l.w, &filter("all", "idea", None, ""));
    assert_eq!(statements(&v, "directions").len(), 1);
    assert_eq!(v["counts"]["all"], 1);
    assert_eq!(v["counts"]["dead_ends"], 2);
    let v = page(&l.w, &filter("held", "all", None, ""));
    assert_eq!(v["directions"], json!([]));
    assert_eq!(
        v["counts"]["open"], 3,
        "the segment still shows what the other statuses hold"
    );
    let v = page(&l.w, &filter("", "", Some(&l.atlas), ""));
    assert_eq!(statements(&v, "directions").len(), 2);
    assert_eq!(
        statements(&v, "dead_ends"),
        ["Loading nomic-embed directly in Rust via ort"]
    );
    let v = page(&l.w, &filter("all", "all", None, "  intel  ORT "));
    assert_eq!(v["directions"], json!([]));
    assert_eq!(
        v["dead_ends"][0]["id"],
        l.ort.as_str(),
        "the reason is searched too"
    );
    let v = page(&l.w, &filter("all", "all", None, "100%"));
    assert_eq!(
        v["counts"]["all"], 0,
        "a percent sign is a character, not a wildcard"
    );
    let two = Filter {
        limit: Some(2),
        ..Filter::default()
    };
    let v = page(&l.w, &two);
    assert_eq!(statements(&v, "directions").len(), 2);
    assert_eq!(v["counts"]["all"], 3);

    assert!(
        invalid(Filter::new(Some("done".into()), None, None, None, None, None).unwrap_err())
            .contains("status")
    );
    assert!(
        invalid(Filter::new(None, Some("wish".into()), None, None, None, None).unwrap_err())
            .contains("kind")
    );
}

#[test]
fn one_direction_shows_the_original_words_by_their_offsets() {
    let l = lab();
    let r = l.w.db.reader().unwrap();
    let v = get(&r, &l.seat).unwrap();
    assert_eq!(
        v["direction"]["statement"],
        "What if pricing were per seat?"
    );
    let e = &v["evidence"][0];
    assert_eq!(e["record_id"], l.recs[0].as_str());
    assert_eq!(
        (e["quote_start"].clone(), e["quote_end"].clone()),
        (json!(10), json!(50))
    );
    assert_eq!(
        e["quote"], "was wäre, wenn der Preis pro Platz gilt?",
        "offsets count characters"
    );
    assert_eq!(e["whole"], false);
    assert_eq!(e["speaker"], "user");
    assert_eq!(e["conversation"], "Conversation c1");
    assert_eq!(e["withheld"], false);
    assert_eq!(v["outcomes"], json!([]));
    assert_eq!(v["dead_ends"], json!([]));
    // without offsets the start of the record stands for it
    let v = get(&r, &l.canvas).unwrap();
    assert_eq!(v["evidence"][0]["whole"], true);
    assert_eq!(
        v["evidence"][0]["quote"],
        "what if the notes come out as an Obsidian canvas?"
    );
    // a dead end with the direction it ended
    let v = get(&r, &l.ort).unwrap();
    assert_eq!(v["dead_end"]["reason"], "ort crashes on Intel Macs.");
    assert_eq!(v["dead_end"]["direction"], Value::Null);
    assert_eq!(v["evidence"][0]["record_id"], l.recs[3].as_str());
    let v = get(&r, &l.survey).unwrap();
    assert_eq!(v["dead_ends"][0]["statement"], "Survey for the thesis");
    drop(r);
    // words of a hidden record are not shown
    l.w.db
        .writer()
        .execute(
            "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE id = ?1",
            [&l.recs[0]],
        )
        .unwrap();
    let v = get(&l.w.db.reader().unwrap(), &l.seat).unwrap();
    assert_eq!(v["evidence"][0]["withheld"], true);
    assert_eq!(v["evidence"][0]["quote"], Value::Null);
    assert!(matches!(
        get(&l.w.db.reader().unwrap(), "dir_00000000000000000000000000"),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        get(&l.w.db.reader().unwrap(), "dead_00000000000000000000000000"),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn an_outcome_is_a_new_sealed_entry_and_the_idea_stays_as_it_is() {
    let l = lab();
    let first_seq = l.w.seq_of(&l.recs[0]);
    let head_before: i64 = l.w.one("SELECT max(seq) FROM ledger_entries");
    let v = l.w.write(|c, ledger| {
        record_outcome(
            c,
            ledger,
            &l.seat,
            &NewOutcome {
                status: "held".into(),
                text: "  Three clients took the per-seat offer.  ".into(),
                evidence: vec![l.recs[1].clone(), l.recs[1].clone()],
            },
        )
        .unwrap()
    });
    let seq = v["outcome_seq"].as_i64().unwrap();
    assert_eq!(seq, head_before + 1);
    let d = &v["direction"];
    assert_eq!(d["status"], "held");
    assert_eq!(d["statement"], "What if pricing were per seat?");
    assert_eq!(d["first_seq"], first_seq);
    assert_eq!(d["outcome_seq"], seq);
    assert_eq!(d["by_person"], true);
    assert_eq!(d["attempts"], 1);
    assert_eq!(d["lifeline"][1]["what"], "held");
    assert_eq!(d["lifeline"][1]["seq"], seq);
    let o = &v["outcomes"][0];
    assert_eq!(o["status"], "held");
    assert_eq!(o["result"], "confirmed");
    assert_eq!(o["note"], "Three clients took the per-seat offer.");
    assert_eq!(o["detected_by"], "user");
    assert_eq!(o["evidence"], json!([l.recs[1]]));
    let (op, author, refers): (String, String, i64) =
        l.w.db
            .reader()
            .unwrap()
            .query_row(
                "SELECT op, author, refers_to_seq FROM ledger_entries WHERE seq = ?1",
                [seq],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
    assert_eq!(
        (op.as_str(), author.as_str(), refers),
        ("outcome", "human", first_seq)
    );
    let mark: String = l.w.one(&format!(
        "SELECT value FROM human_overrides WHERE object_type = 'direction' AND object_id = '{}' AND field = 'status'",
        l.seat
    ));
    assert_eq!(mark, "held");

    // a second outcome moves the status on; both stay on the lifeline
    let v = l.w.write(|c, ledger| {
        record_outcome(
            c,
            ledger,
            &l.seat,
            &NewOutcome {
                status: "dropped".into(),
                ..NewOutcome::default()
            },
        )
        .unwrap()
    });
    assert_eq!(v["direction"]["status"], "dropped");
    assert_eq!(v["outcomes"].as_array().unwrap().len(), 2);
    assert_eq!(v["outcomes"][1]["note"], Value::Null);
    let page = page(&l.w, &Filter::default());
    assert_eq!(page["counts"]["dropped"], 1);
    assert_eq!(page["counts"]["open"], 2);

    let bad = |o: NewOutcome, id: &str| {
        l.w.write(|c, ledger| record_outcome(c, ledger, id, &o).unwrap_err())
    };
    let open = NewOutcome {
        status: "open".into(),
        ..NewOutcome::default()
    };
    assert!(invalid(bad(open, &l.canvas)).contains("result"));
    let long = NewOutcome {
        status: "held".into(),
        text: "x".repeat(241),
        ..NewOutcome::default()
    };
    assert!(invalid(bad(long, &l.canvas)).contains("longer"));
    let held = NewOutcome {
        status: "held".into(),
        ..NewOutcome::default()
    };
    assert!(matches!(
        bad(held.clone(), "dir_00000000000000000000000000"),
        Error::NotFound(_)
    ));
    let unknown = NewOutcome {
        evidence: vec!["rec_00000000000000000000000000".into()],
        ..held
    };
    assert!(matches!(bad(unknown, &l.canvas), Error::NotFound(_)));
    assert_eq!(
        l.w.one::<String>(&format!(
            "SELECT status FROM directions WHERE id = '{}'",
            l.canvas
        )),
        "open"
    );
}

#[test]
fn a_person_adds_a_direction_in_their_own_sealed_words() {
    let l = lab();
    let space = cortex_core::spaces_view::create(
        &l.w.db.writer(),
        T0,
        &cortex_core::spaces_view::NewSpace {
            name: "Building".into(),
            ..Default::default()
        },
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let v = l.w.write(|c, ledger| {
        add(
            c,
            ledger,
            &NewDirection {
                statement: "  What if the brief is read aloud each morning?  ".into(),
                kind: Some("hypothesis".into()),
                space: Some(space.clone()),
                project: Some(l.atlas.clone()),
                ..NewDirection::default()
            },
        )
        .unwrap()
    });
    let d = &v["direction"];
    assert_eq!(
        d["statement"],
        "What if the brief is read aloud each morning?"
    );
    assert_eq!(d["kind"], "hypothesis");
    assert_eq!(d["status"], "open");
    assert_eq!(d["author"], "human");
    assert_eq!(d["by_person"], true);
    assert_eq!(d["verified"], true, "sealed live, the time is proven");
    assert_eq!(d["space"]["name"], "Building");
    assert_eq!(d["project"]["name"], "Atlas");
    let e = &v["evidence"][0];
    assert_eq!(e["quote"], "What if the brief is read aloud each morning?");
    assert_eq!(e["author"], "human");
    assert_eq!(e["seq"], d["first_seq"]);
    let rec = e["record_id"].as_str().unwrap();
    let (author, space_id): (String, Option<String>) =
        l.w.db
            .reader()
            .unwrap()
            .query_row(
                "SELECT author, space_id FROM records WHERE id = ?1",
                [rec],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
    assert_eq!((author.as_str(), space_id), ("human", Some(space)));
    assert_eq!(
        page(&l.w, &Filter::default())["directions"][0]["id"],
        d["id"]
    );

    let bad = |n: NewDirection| l.w.write(|c, ledger| add(c, ledger, &n).unwrap_err());
    let empty = NewDirection {
        statement: "   ".into(),
        ..NewDirection::default()
    };
    assert!(invalid(bad(empty)).contains("empty"));
    let long = NewDirection {
        statement: "x".repeat(241),
        ..NewDirection::default()
    };
    assert!(invalid(bad(long)).contains("longer"));
    let kind = NewDirection {
        statement: "An idea".into(),
        kind: Some("wish".into()),
        ..NewDirection::default()
    };
    assert!(invalid(bad(kind)).contains("kind"));
    let nowhere = NewDirection {
        statement: "An idea".into(),
        space: Some("spc_00000000000000000000000000".into()),
        ..NewDirection::default()
    };
    assert!(matches!(bad(nowhere), Error::NotFound(_)));
}

#[test]
fn what_the_word_lists_alone_found_is_unconfirmed_and_can_be_removed_for_good() {
    let l = lab();
    l.w.db
        .writer()
        .execute(
            "UPDATE directions SET confidence = 0.35 WHERE id = ?1",
            [&l.canvas],
        )
        .unwrap();
    let v = get(&l.w.db.reader().unwrap(), &l.canvas).unwrap();
    assert_eq!(v["direction"]["unconfirmed"], true);
    let ledger_before: i64 = l.w.one("SELECT count(*) FROM ledger_entries");
    let out = remove(&l.w.db.writer(), T0, &l.canvas).unwrap();
    assert_eq!(out["removed"], l.canvas.as_str());
    assert!(matches!(
        get(&l.w.db.reader().unwrap(), &l.canvas),
        Err(Error::NotFound(_))
    ));
    // the evidence and the mark stay: a later run does not bring it back
    let kept: i64 = l.w.one(&format!(
        "SELECT count(*) FROM provenance WHERE object_type = 'direction' AND object_id = '{}'",
        l.canvas
    ));
    assert_eq!(kept, 1);
    let marked: i64 = l.w.one(&format!(
        "SELECT count(*) FROM human_overrides WHERE object_type = 'direction' AND object_id = '{}' AND field = 'deleted'",
        l.canvas
    ));
    assert_eq!(marked, 1);
    assert_eq!(
        l.w.one::<i64>("SELECT count(*) FROM ledger_entries"),
        ledger_before
    );
    assert_eq!(l.w.one::<i64>("SELECT count(*) FROM records"), 6);
    // a dead end the same way
    remove(&l.w.db.writer(), T0, &l.ort).unwrap();
    assert_eq!(page(&l.w, &Filter::default())["counts"]["dead_ends"], 1);
    assert!(matches!(
        remove(&l.w.db.writer(), T0, &l.ort),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn a_person_edits_the_words_and_reopens_and_the_sealed_entry_stays() {
    let l = lab();
    let first_seq = l.w.seq_of(&l.recs[0]);
    let head_before: i64 = l.w.one("SELECT max(seq) FROM ledger_entries");
    let v = l.w.write(|c, _| {
        update(
            c,
            T0 + 5,
            &l.seat,
            &DirectionPatch {
                statement: Some("  What if pricing were per seat and per year?  ".into()),
                status: None,
            },
        )
        .unwrap()
    });
    let d = &v["direction"];
    assert_eq!(
        d["statement"],
        "What if pricing were per seat and per year?"
    );
    assert_eq!(d["first_seq"], first_seq);
    assert_eq!(d["by_person"], true);
    // the original words are still quoted from the sealed record
    assert_eq!(
        v["evidence"][0]["quote"],
        "was wäre, wenn der Preis pro Platz gilt?"
    );
    let marked: String = l.w.one(&format!(
        "SELECT value FROM human_overrides WHERE object_type = 'direction' AND object_id = '{}' AND field = 'statement'",
        l.seat
    ));
    assert_eq!(marked, "What if pricing were per seat and per year?");
    // nothing was sealed for an edit; the old row is in the versions
    let head: i64 = l.w.one("SELECT max(seq) FROM ledger_entries");
    assert_eq!(head, head_before);

    // an outcome, then reopen: open again, the outcome stays as a dated entry
    l.w.write(|c, ledger| {
        record_outcome(
            c,
            ledger,
            &l.seat,
            &NewOutcome {
                status: "dropped".into(),
                text: "Not now.".into(),
                evidence: vec![],
            },
        )
        .unwrap()
    });
    let v = l.w.write(|c, _| {
        update(
            c,
            T0 + 9,
            &l.seat,
            &DirectionPatch {
                statement: None,
                status: Some("open".into()),
            },
        )
        .unwrap()
    });
    assert_eq!(v["direction"]["status"], "open");
    assert_eq!(v["direction"]["outcome_seq"], Value::Null);
    assert_eq!(v["outcomes"].as_array().unwrap().len(), 1);
    let status: String = l.w.one(&format!(
        "SELECT value FROM human_overrides WHERE object_type = 'direction' AND object_id = '{}' AND field = 'status'",
        l.seat
    ));
    assert_eq!(status, "open");

    // what is refused
    let bad = |id: &str, statement: Option<&str>, status: Option<&str>| -> Error {
        l.w.write(|c, _| {
            update(
                c,
                T0 + 10,
                id,
                &DirectionPatch {
                    statement: statement.map(str::to_string),
                    status: status.map(str::to_string),
                },
            )
            .unwrap_err()
        })
    };
    assert!(matches!(bad(&l.seat, Some("   "), None), Error::Invalid(_)));
    assert!(matches!(
        bad(&l.seat, Some(&"x".repeat(241)), None),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(&l.seat, None, Some("held")),
        Error::Invalid(_)
    ));
    assert!(matches!(bad(&l.ort, None, Some("open")), Error::Invalid(_)));
    assert!(matches!(
        bad("dir_00000000000000000000000000", Some("x"), None),
        Error::NotFound(_)
    ));
    // a dead end's words can be edited
    let v = l.w.write(|c, _| {
        update(
            c,
            T0 + 11,
            &l.ort,
            &DirectionPatch {
                statement: Some("Loading nomic-embed via ort".into()),
                status: None,
            },
        )
        .unwrap()
    });
    assert_eq!(v["dead_end"]["statement"], "Loading nomic-embed via ort");
    assert_eq!(v["dead_end"]["by_person"], true);
}
