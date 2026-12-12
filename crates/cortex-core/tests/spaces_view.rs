//! Navigator → Spaces (08 §5.6, 03 §10.1, 05 §4.2): the list with counts and the row of what is in
//! no space, making and changing a space, the question before a sensitive space is opened to every
//! AI, the order, deleting, and moving a conversation, a project or a record with the mark the
//! classify step looks for.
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

use cortex_core::classify::{classify_pending, ClassifyRun};
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::spaces_view::{
    create, delete, get, list, move_to, reorder, update, NewSpace, Opening, SpacePatch, NAME_TAKEN,
    NEEDS_YES, PALETTE,
};
use cortex_core::Error;
use serde_json::{json, Value};
use views_common::{world, World, T0};

fn new(name: &str) -> NewSpace {
    NewSpace {
        name: name.into(),
        ..NewSpace::default()
    }
}

fn make(w: &World, name: &str) -> String {
    let v = create(&w.db.writer(), T0, &new(name)).unwrap();
    v["id"].as_str().unwrap().to_string()
}

fn view(w: &World) -> Value {
    list(&w.db.reader().unwrap()).unwrap()
}

fn marks(w: &World, object_type: &str, id: &str) -> Vec<(String, Option<String>)> {
    let r = w.db.reader().unwrap();
    let mut st = r
        .prepare("SELECT field, value FROM human_overrides WHERE object_type = ?1 AND object_id = ?2 ORDER BY field")
        .unwrap();
    let rows = st
        .query_map([object_type, id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn invalid(e: Error) -> String {
    match e {
        Error::Invalid(m) => m,
        other => panic!("expected an invalid-argument error, got {other}"),
    }
}

#[test]
fn an_empty_record_has_no_spaces_and_counts_what_is_unsorted() {
    let w = world();
    let v = view(&w);
    assert_eq!(v["spaces"], json!([]));
    assert_eq!(v["unsorted"], json!({"records": 0, "notes": 0}));
    w.add(
        "c1",
        None,
        &[
            ("user", "Wo liegt das Schema?"),
            ("assistant", "In migrations."),
        ],
    );
    assert_eq!(view(&w)["unsorted"]["records"], 2);
}

#[test]
fn new_spaces_get_palette_colours_a_slug_and_the_last_place() {
    let w = world();
    let a = create(&w.db.writer(), T0, &new("  Client   Work ")).unwrap();
    assert_eq!(a["name"], "Client Work");
    assert_eq!(a["slug"], "client-work");
    assert_eq!(a["color"], PALETTE[0]);
    assert_eq!(a["ai_access"], "all");
    assert_eq!(a["sealed"], false);
    assert_eq!(a["created_by"], "user");
    assert_eq!(a["sort"], 1);
    assert_eq!(a["records"], 0);
    let b = create(
        &w.db.writer(),
        T0,
        &NewSpace {
            name: "Client-Work!".into(),
            description: Some("  Offers and invoices ".into()),
            color: Some("#00b3ff".into()),
            ai_access: Some("none".into()),
        },
    )
    .unwrap();
    assert_eq!(b["slug"], "client-work-2", "a slug is never used twice");
    assert_eq!(b["color"], "#00B3FF");
    assert_eq!(b["description"], "Offers and invoices");
    assert_eq!(b["ai_access"], "none");
    assert_eq!(b["sort"], 2);
    let c = create(&w.db.writer(), T0, &new("Écriture")).unwrap();
    assert_eq!(c["color"], PALETTE[1], "the next colour no space has");
    assert_eq!(c["slug"], "criture");
    let all = view(&w);
    let names: Vec<&str> = all["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Client Work", "Client-Work!", "Écriture"]);

    let taken = invalid(create(&w.db.writer(), T0, &new("client work")).unwrap_err());
    assert!(taken.starts_with(NAME_TAKEN), "{taken}");
    assert!(invalid(create(&w.db.writer(), T0, &new("   ")).unwrap_err()).contains("name"));
    let long = "x".repeat(61);
    assert!(invalid(create(&w.db.writer(), T0, &new(&long)).unwrap_err()).contains("longer"));
    let bad = NewSpace {
        name: "Other".into(),
        color: Some("violet".into()),
        ..NewSpace::default()
    };
    assert!(invalid(create(&w.db.writer(), T0, &bad).unwrap_err()).contains("colour"));
}

#[test]
fn medical_starts_local_only_and_opening_it_to_every_ai_needs_a_yes() {
    let w = world();
    // 03 §10.1, T-31: whatever the caller asks for
    let m = create(
        &w.db.writer(),
        T0,
        &NewSpace {
            name: "medical".into(),
            ai_access: Some("all".into()),
            ..NewSpace::default()
        },
    )
    .unwrap();
    assert_eq!(m["ai_access"], "local_only");
    assert_eq!(m["sensitive"], true);
    let id = m["id"].as_str().unwrap();
    let open = SpacePatch {
        ai_access: Some("all".into()),
        ..SpacePatch::default()
    };
    let refused = invalid(update(&w.db.writer(), T0, id, &open).unwrap_err());
    assert!(refused.starts_with(NEEDS_YES), "{refused}");
    assert_eq!(
        get(&w.db.reader().unwrap(), id).unwrap()["ai_access"],
        "local_only"
    );
    // closing it further needs no question
    let none = SpacePatch {
        ai_access: Some("none".into()),
        ..SpacePatch::default()
    };
    assert_eq!(
        update(&w.db.writer(), T0, id, &none).unwrap()["ai_access"],
        "none"
    );
    let yes = SpacePatch {
        confirmed: true,
        ..open
    };
    assert_eq!(
        update(&w.db.writer(), T0, id, &yes).unwrap()["ai_access"],
        "all"
    );
    assert_eq!(
        marks(&w, "space", id),
        [("ai_access".to_string(), Some("all".to_string()))]
    );

    // a sealed space asks too; an ordinary one does not
    let work = make(&w, "Work");
    let all = SpacePatch {
        ai_access: Some("all".into()),
        ..SpacePatch::default()
    };
    let local = SpacePatch {
        ai_access: Some("local_only".into()),
        sealed: Some(true),
        ..SpacePatch::default()
    };
    let v = update(&w.db.writer(), T0, &work, &local).unwrap();
    assert_eq!(
        (v["sealed"].clone(), v["sensitive"].clone()),
        (json!(true), json!(true))
    );
    assert!(invalid(update(&w.db.writer(), T0, &work, &all).unwrap_err()).starts_with(NEEDS_YES));
    let unseal = SpacePatch {
        sealed: Some(false),
        ai_access: Some("all".into()),
        ..SpacePatch::default()
    };
    let v = update(&w.db.writer(), T0, &work, &unseal).unwrap();
    assert_eq!(
        (v["sealed"].clone(), v["ai_access"].clone()),
        (json!(false), json!("all"))
    );
    let unknown = SpacePatch {
        ai_access: Some("everyone".into()),
        ..SpacePatch::default()
    };
    assert!(
        invalid(update(&w.db.writer(), T0, &work, &unknown).unwrap_err()).contains("ai_access")
    );
}

#[test]
fn rename_describe_colour_and_order_are_marked_as_the_persons() {
    let w = world();
    let a = make(&w, "Business");
    let b = make(&w, "Writing");
    let c = make(&w, "Building");
    let patch = SpacePatch {
        name: Some("Studio".into()),
        description: Some("Client work, offers, invoices".into()),
        color: Some("#4cff9a".into()),
        ..SpacePatch::default()
    };
    let v = update(&w.db.writer(), T0, &a, &patch).unwrap();
    assert_eq!(v["name"], "Studio");
    assert_eq!(v["slug"], "business", "the slug stays");
    assert_eq!(v["description"], "Client work, offers, invoices");
    assert_eq!(v["color"], "#4CFF9A");
    assert_eq!(
        marks(&w, "space", &a),
        [
            ("color".to_string(), Some("#4CFF9A".to_string())),
            (
                "description".to_string(),
                Some("Client work, offers, invoices".to_string())
            ),
            ("name".to_string(), Some("Studio".to_string())),
        ]
    );
    // the same name in another case is this space's own name; another space's name is taken
    let same = SpacePatch {
        name: Some("STUDIO".into()),
        ..SpacePatch::default()
    };
    assert_eq!(
        update(&w.db.writer(), T0, &a, &same).unwrap()["name"],
        "STUDIO"
    );
    let taken = SpacePatch {
        name: Some("writing".into()),
        ..SpacePatch::default()
    };
    assert!(invalid(update(&w.db.writer(), T0, &a, &taken).unwrap_err()).starts_with(NAME_TAKEN));
    let clear = SpacePatch {
        description: Some("  ".into()),
        ..SpacePatch::default()
    };
    assert_eq!(
        update(&w.db.writer(), T0, &a, &clear).unwrap()["description"],
        Value::Null
    );
    assert!(matches!(
        update(&w.db.writer(), T0, "spc_00000000000000000000000000", &clear),
        Err(Error::NotFound(_))
    ));

    let order = |v: &Value| -> Vec<String> {
        v["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_string())
            .collect()
    };
    let v = reorder(&w.db.writer(), &[c.clone(), a.clone()]).unwrap();
    assert_eq!(
        order(&v),
        [c.clone(), a.clone(), b.clone()],
        "spaces not named keep their order after"
    );
    assert_eq!(v["spaces"][0]["sort"], 1);
    assert!(matches!(
        reorder(
            &w.db.writer(),
            &["spc_00000000000000000000000000".to_string()]
        ),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn moving_a_conversation_takes_its_records_and_writes_the_mark_classify_reads() {
    let w = world();
    let building = make(&w, "Building");
    let home = make(&w, "Home");
    let (conv, recs) = w.add(
        "c1",
        None,
        &[
            ("user", "Was macht die Merge-Queue?"),
            ("assistant", "She orders changes by their vector clocks."),
            ("user", "ok, und der Kompost im Garten?"),
        ],
    );
    // one record the person placed by hand stays where it is
    move_to(
        &w.db.writer(),
        T0,
        "record",
        &recs[2],
        Some(&home),
        Opening::Confirmed,
    )
    .unwrap();
    let v = move_to(
        &w.db.writer(),
        T0 + 1,
        "conversation",
        &conv,
        Some(&building),
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(v["records"], 2);
    assert_eq!(
        marks(&w, "conversation", &conv),
        [("space".to_string(), Some(building.clone()))]
    );
    assert_eq!(
        marks(&w, "record", &recs[2]),
        [("space".to_string(), Some(home.clone()))]
    );
    let counts = |w: &World, id: &str| get(&w.db.reader().unwrap(), id).unwrap()["records"].clone();
    assert_eq!(counts(&w, &building), 2);
    assert_eq!(counts(&w, &home), 1);
    assert_eq!(view(&w)["unsorted"]["records"], 0);
    let conf: f64 = w.one(&format!(
        "SELECT space_conf FROM records WHERE id = '{}'",
        recs[0]
    ));
    assert!((conf - 1.0).abs() < 1e-9);
    let by: String = w.one(&format!(
        "SELECT created_by FROM record_annotations WHERE record_id = '{}' AND field = 'space' AND is_current = 1",
        recs[2]
    ));
    assert_eq!(by, "user");

    // a later run: new records of the conversation follow the person's space, the hand-placed one stays
    let (_, more) = w.add(
        "c1",
        None,
        &[("user", "Und die Vektoruhren laufen pro Gerät?")],
    );
    let tok = Cl100k::new().unwrap();
    classify_pending(&w.db, &w.clock, &ClassifyRun::new(&tok, None)).unwrap();
    let space_of = |w: &World, rec: &str| -> Option<String> {
        w.one(&format!("SELECT space_id FROM records WHERE id = '{rec}'"))
    };
    assert_eq!(space_of(&w, &more[0]), Some(building.clone()));
    assert_eq!(space_of(&w, &recs[0]), Some(building.clone()));
    assert_eq!(space_of(&w, &recs[2]), Some(home.clone()));

    // moving again replaces the mark; "Leave unsorted" is a decision too
    move_to(
        &w.db.writer(),
        T0 + 2,
        "conversation",
        &conv,
        None,
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(
        marks(&w, "conversation", &conv),
        [("space".to_string(), None)]
    );
    assert_eq!(space_of(&w, &recs[0]), None);
    assert_eq!(space_of(&w, &recs[2]), Some(home.clone()));
    assert_eq!(counts(&w, &building), 0);

    assert!(matches!(
        move_to(
            &w.db.writer(),
            T0,
            "conversation",
            "conv_00000000000000000000000000",
            Some(&home),
            Opening::Confirmed
        ),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        move_to(
            &w.db.writer(),
            T0,
            "conversation",
            &conv,
            Some("spc_00000000000000000000000000"),
            Opening::Confirmed
        ),
        Err(Error::NotFound(_))
    ));
    assert!(invalid(
        move_to(&w.db.writer(), T0, "note", "x", None, Opening::Confirmed).unwrap_err()
    )
    .contains("move"));
}

#[test]
fn moving_a_project_takes_its_conversations_unless_a_person_placed_them() {
    let w = world();
    let building = make(&w, "Building");
    let writing = make(&w, "Writing");
    let (c1, r1) = w.add(
        "c1",
        Some("/Users/lena/code/atlas"),
        &[("user", "Wo liegt das Schema?")],
    );
    let (c2, r2) = w.add(
        "c2",
        Some("/Users/lena/code/atlas"),
        &[("user", "Der Blogtext zum Atlas")],
    );
    let project: String = w.one("SELECT id FROM projects WHERE path = '/Users/lena/code/atlas'");
    move_to(
        &w.db.writer(),
        T0,
        "conversation",
        &c2,
        Some(&writing),
        Opening::Confirmed,
    )
    .unwrap();
    let v = move_to(
        &w.db.writer(),
        T0 + 1,
        "project",
        &project,
        Some(&building),
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(v["records"], 1);
    assert_eq!(
        marks(&w, "project", &project),
        [("space".to_string(), Some(building.clone()))]
    );
    let space_of = |table: &str, id: &str| -> Option<String> {
        w.one(&format!("SELECT space_id FROM {table} WHERE id = '{id}'"))
    };
    assert_eq!(space_of("projects", &project), Some(building.clone()));
    assert_eq!(space_of("conversations", &c1), Some(building.clone()));
    assert_eq!(space_of("records", &r1[0]), Some(building.clone()));
    assert_eq!(space_of("conversations", &c2), Some(writing.clone()));
    assert_eq!(space_of("records", &r2[0]), Some(writing));
}

#[test]
fn deleting_a_space_leaves_its_entries_unsorted_and_forgets_nothing() {
    let w = world();
    let building = make(&w, "Building");
    let home = make(&w, "Home");
    let (conv, recs) = w.add(
        "c1",
        None,
        &[("user", "Merge-Queue"), ("assistant", "Vector clocks.")],
    );
    move_to(
        &w.db.writer(),
        T0,
        "conversation",
        &conv,
        Some(&building),
        Opening::Confirmed,
    )
    .unwrap();
    let records_before: i64 = w.one("SELECT count(*) FROM records");
    let ledger_before: i64 = w.one("SELECT count(*) FROM ledger_entries");
    let v = delete(&w.db.writer(), &building).unwrap();
    assert_eq!(v, json!({"deleted": true, "records": 2, "notes": 0}));
    let after = view(&w);
    assert_eq!(after["spaces"].as_array().unwrap().len(), 1);
    assert_eq!(after["spaces"][0]["id"], home.as_str());
    assert_eq!(after["unsorted"]["records"], 2);
    assert_eq!(w.one::<i64>("SELECT count(*) FROM records"), records_before);
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM ledger_entries"),
        ledger_before
    );
    assert_eq!(
        w.one::<Option<String>>(&format!(
            "SELECT space_id FROM records WHERE id = '{}'",
            recs[0]
        )),
        None
    );
    assert_eq!(
        marks(&w, "conversation", &conv),
        [],
        "a mark that points at the space goes with it"
    );
    assert_eq!(
        w.one::<i64>(
            "SELECT count(*) FROM space_stats WHERE space_key NOT IN ('', (SELECT id FROM spaces))"
        ),
        0
    );
    assert!(matches!(
        delete(&w.db.writer(), &building),
        Err(Error::NotFound(_))
    ));
}
