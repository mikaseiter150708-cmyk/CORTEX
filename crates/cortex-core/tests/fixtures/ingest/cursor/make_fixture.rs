//! Test helper (spec/04 fixtures): builds a Cursor `state.vscdb` with both chat formats.
//! Used by the cursor importer tests; all content invented.
use rusqlite::Connection;

/// Create `state.vscdb` and `workspace.json` inside `dir`.
pub fn make_cursor_fixture(dir: &std::path::Path) -> rusqlite::Result<()> {
    std::fs::create_dir_all(dir)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let c = Connection::open(dir.join("state.vscdb"))?;
    c.execute_batch(
        "CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);
                     CREATE TABLE cursorDiskKV (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);",
    )?;
    let composer = r#"{"composerId":"c1","name":"Fix merge loop","createdAt":1772485200000,"lastUpdatedAt":1772485500000,
        "fullConversationHeadersOnly":[{"bubbleId":"b1","type":1},{"bubbleId":"b2","type":2},{"bubbleId":"b3","type":2},{"bubbleId":"b4","type":1}]}"#;
    c.execute(
        "INSERT INTO cursorDiskKV VALUES ('composerData:c1', ?1)",
        [composer],
    )?;
    let bubbles = [
        (
            "b1",
            r#"{"type":1,"text":"Why does the merge loop skip the last row?","createdAt":1772485200100}"#,
        ),
        (
            "b2",
            r#"{"type":2,"text":"The range is exclusive; use 0..=last.","createdAt":1772485210000}"#,
        ),
        (
            "b3",
            r#"{"type":2,"text":"","toolFormerData":{"name":"run_terminal_cmd","rawArgs":"{\"command\":\"cargo test\"}","status":"completed"},"timingInfo":{"clientStartTime":1772485220000}}"#,
        ),
        (
            "b4",
            r#"{"type":1,"text":"Great, that fixed it.","createdAt":1772485300000}"#,
        ),
    ];
    for (id, json) in bubbles {
        c.execute(
            "INSERT INTO cursorDiskKV VALUES (?1, ?2)",
            [format!("bubbleId:c1:{id}"), json.to_string()],
        )?;
    }
    let old = r#"{"tabs":[{"tabId":"t1","chatTitle":"Old chat","bubbles":[{"type":"user","text":"Explain lifetimes"},{"type":"ai","text":"A lifetime names how long a reference is valid.","modelType":"gpt-test-4"}]}]}"#;
    c.execute(
        "INSERT INTO ItemTable VALUES ('workbench.panel.aichat.view.aichat.chatdata', ?1)",
        [old],
    )?;
    c.execute(
        "INSERT INTO ItemTable VALUES ('composer.composerData', ?1)",
        [r#"{"allComposers":[{"composerId":"c1"}]}"#],
    )?;
    std::fs::write(
        dir.join("workspace.json"),
        r#"{"folder":"file:///Users/lena/code/atlas"}"#,
    )
    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(())
}
