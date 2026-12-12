//! spec/19 Schema-Ergänzungen: `fields`, `record_fields`, `transfers` and the extended `bridges`; plus the
//! migration run filling a gap below an already applied version (parallel branches, D-045).
#![allow(clippy::unwrap_used, reason = "tests")]

use cortex_core::db::{self, Db};
use rusqlite::params;

fn open() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[4u8; 32]).unwrap();
    (dir, db)
}

#[test]
fn fields_and_weights_follow_the_spec() {
    let (_d, db) = open();
    let w = db.writer();
    w.execute(
        // the taxonomy of V0036 holds ids 1–41; these two are the person's own
        "INSERT INTO fields(id, name, custom) VALUES (101, 'Astronomy', 1), (102, 'Sailing', 1)",
        [],
    )
    .unwrap();
    // names are unique
    assert!(w
        .execute("INSERT INTO fields(name) VALUES ('Astronomy')", [])
        .is_err());
    // a child field, added by the person
    w.execute(
        "INSERT INTO fields(name, parent_id, custom) VALUES ('Radio astronomy', 101, 1)",
        [],
    )
    .unwrap();
    // record_fields needs a real record and a weight in (0, 1]
    assert!(w
        .execute(
            "INSERT INTO record_fields(record_id, field_id, weight) VALUES ('rec_missing', 101, 0.5)",
            []
        )
        .is_err());
    let cols: Vec<String> = w
        .prepare("SELECT name FROM pragma_table_info('record_fields')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(cols, ["record_id", "field_id", "weight", "run_id"]);
    let sql: String = w
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'record_fields'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(sql.contains("weight > 0 AND weight <= 1"));
}

#[test]
fn bridges_is_extended_not_duplicated() {
    let (_d, db) = open();
    let w = db.writer();
    let tables: i64 = w
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'bridges'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 1);
    // an old-style bridge (two distant thoughts) still works without the new columns
    w.execute(
        "INSERT INTO bridges(id, a_type, a_id, c_type, c_id, status, created_at) VALUES ('b1','record','r1','record','r2','candidate',1)",
        [],
    )
    .unwrap();
    // a field bridge: evidence from two fields, the object that connects them, fields, strength, first date
    w.execute(
        "INSERT INTO bridges(id, a_type, a_id, c_type, c_id, status, created_at, object_type, object_id, fields_json, strength, first_at)
         VALUES ('b2','record','r3','record','r4','candidate',2,'note','note_x', ?1, 0.8, 1)",
        params![serde_json::json!([1, 2]).to_string()],
    )
    .unwrap();
    assert!(w
        .execute(
            "UPDATE bridges SET object_type = 'spreadsheet' WHERE id = 'b2'",
            []
        )
        .is_err());
    assert!(w
        .execute(
            "UPDATE bridges SET fields_json = 'not json' WHERE id = 'b2'",
            []
        )
        .is_err());
}

#[test]
fn transfers_connect_two_different_fields() {
    let (_d, db) = open();
    let w = db.writer();
    w.execute(
        // the taxonomy of V0036 holds ids 1–41; these two are the person's own
        "INSERT INTO fields(id, name, custom) VALUES (101, 'Astronomy', 1), (102, 'Sailing', 1)",
        [],
    )
    .unwrap();
    let id = cortex_core::ids::new_id("trf");
    w.execute(
        "INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at) VALUES (?1, 101, 102, 10, 90, 0.86, 120, 5)",
        [&id],
    )
    .unwrap();
    // not from a field to itself, not twice for the same pair of entries, similarity within (0, 1]
    let again = cortex_core::ids::new_id("trf");
    assert!(w
        .execute("INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at) VALUES (?1, 101, 101, 11, 91, 0.9, 1, 5)", [&again])
        .is_err());
    assert!(w
        .execute("INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at) VALUES (?1, 101, 102, 10, 90, 0.9, 1, 5)", [&again])
        .is_err());
    assert!(w
        .execute("INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at) VALUES (?1, 101, 102, 12, 92, 1.2, 1, 5)", [&again])
        .is_err());
}

#[test]
fn a_version_below_the_highest_applied_one_is_still_applied() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cortex.db");
    {
        let db = Db::open(&path, &[4u8; 32]).unwrap();
        assert_eq!(db.schema_version().unwrap(), db::latest_version());
        // as if this record had been migrated by a build that did not carry version 12 yet
        let w = db.writer();
        w.execute_batch(
            "DROP TABLE anatomy_assignment; DROP TABLE anatomy_regions; DROP TABLE camera_bookmarks;
             DELETE FROM schema_migrations WHERE version = 12;",
        )
        .unwrap();
    }
    let db = Db::open(&path, &[4u8; 32]).unwrap();
    let w = db.writer();
    let n: i64 = w
        .query_row(
            "SELECT count(*) FROM schema_migrations WHERE version = 12",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        n, 1,
        "version 12 was applied although higher versions were already there"
    );
    let t: i64 = w
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'camera_bookmarks'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(t, 1);
}
