//! Schema of spec/15 (Learn, Notebooks) as migrated in V0011 (D-028): built-in note types exist, AI
//! card proposals stay inert until accepted, cards cascade with their note, and the replaced V0005
//! tables are gone.
#![allow(clippy::unwrap_used, reason = "tests")]

use cortex_core::db::Db;

const DECK: &str = "dck_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD";
const NOTE: &str = "cnt_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD";

#[test]
fn learn_and_notebook_tables() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[2u8; 32]).unwrap();
    let w = db.writer();
    let n: i64 = w
        .query_row(
            "SELECT count(*) FROM note_types WHERE created_at = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 7, "seven standard note types (15 A2)");
    for gone in ["review_cards", "review_log", "studio_items"] {
        let c: i64 = w
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = ?1",
                [gone],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(c, 0, "{gone} is replaced by spec/15");
    }
    w.execute(
        "INSERT INTO decks(id, name, created_at) VALUES (?1, 'Uni::Bio', 1)",
        [DECK],
    )
    .unwrap();
    // a user's card must be accepted at creation; an AI proposal may stay open (test 13)
    assert!(w
        .execute(
            "INSERT INTO card_notes(id, note_type_id, deck_id, fields_json, created_by, created_at, updated_at)
             VALUES ('cnt_01JF8ZQ4M3V6W9X2Y5Z7A8B9CE', 'basic', ?1, '[\"a\",\"b\"]', 'user', 1, 1)",
            [DECK],
        )
        .is_err());
    w.execute(
        "INSERT INTO card_notes(id, note_type_id, deck_id, fields_json, created_by, source_type, source_id, quote,
           created_at, updated_at)
         VALUES (?1, 'cloze', ?2, '[\"{{c1::ATP}} and {{c2::NADH}}\",\"\"]', 'ai', 'note',
           'note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'ATP and NADH', 1, 1)",
        [NOTE, DECK],
    )
    .unwrap();
    for (i, ord) in [(0, 0), (1, 1)] {
        w.execute(
            "INSERT INTO cards(id, card_note_id, ord) VALUES (?1, ?2, ?3)",
            rusqlite::params![format!("crd_01JF8ZQ4M3V6W9X2Y5Z7A8B9C{i}"), NOTE, ord],
        )
        .unwrap();
    }
    // a rating outside 1–4 is refused
    assert!(w
        .execute(
            "INSERT INTO reviews(id, card_id, rating, reviewed_at, state_before)
             VALUES ('rev_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'crd_01JF8ZQ4M3V6W9X2Y5Z7A8B9C0', 5, 1, 'new')",
            [],
        )
        .is_err());
    w.execute("DELETE FROM card_notes WHERE id = ?1", [NOTE])
        .unwrap();
    let left: i64 = w
        .query_row("SELECT count(*) FROM cards", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0, "cards cascade with their card note");
    // notebooks: an output kind outside the list is refused
    w.execute(
        "INSERT INTO notebooks(id, title, created_at, updated_at) VALUES ('nbk_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'Cells', 1, 1)",
        [],
    )
    .unwrap();
    assert!(w
        .execute(
            "INSERT INTO notebook_outputs(id, notebook_id, kind, content_ref, created_at)
             VALUES ('nbo_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'nbk_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'poem', 'x', 1)",
            [],
        )
        .is_err());
}
