//! Spec 23 §4 / §5 test 11: the look back (`scripts/audit_cli_reads.mjs`) runs on a record and
//! writes its section into the security document itself, between its markers, leaving the rest of
//! the document as it was. An invented record (key file) under this worktree's `target/`, and a
//! copy of a document — never the person's record, never `docs/SECURITY.md` itself.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "tests"
)]

use cortex_core::clock::{Clock as _, SystemClock};
use cortex_core::keys::KeySource;
use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_cortex");

#[test]
fn the_look_back_writes_its_section_into_the_security_document() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/audit-script");
    std::fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("a")
        .tempdir_in(&base)
        .unwrap();
    let folder = dir.path().join("rec");
    {
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let w = record.db.writer();
        for (i, client) in ["cli", "cli", "app"].iter().enumerate() {
            w.execute(
                "INSERT INTO recall_log(id, client, channel, tool, query, latency_ms, created_at) VALUES (?1, ?2, 'cli', 'recall', 'x', 3, ?3)",
                rusqlite::params![format!("rcl_0000000000000000000000000{i}"), client, SystemClock.now_ms()],
            )
            .unwrap();
        }
    }
    let doc = dir.path().join("SECURITY.md");
    std::fs::write(
        &doc,
        "# Security notes\n\nBefore.\n\n<!-- audit-cli-reads:begin -->\nstale table\n<!-- audit-cli-reads:end -->\n\nAfter.\n",
    )
    .unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new("node")
        .arg(root.join("scripts/audit_cli_reads.mjs"))
        .arg("--home")
        .arg(&folder)
        .arg("--bin")
        .arg(BIN)
        .arg("--write-doc")
        .arg(&doc)
        .arg("--label")
        .arg("Invented test record")
        .env("CORTEX_KEY_SOURCE", "file")
        .output()
        .expect("node runs the look back (node must be on PATH for the gate)");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&doc).unwrap();
    assert!(text.starts_with("# Security notes\n\nBefore.\n"), "{text}");
    assert!(text.trim_end().ends_with("After."), "{text}");
    assert!(!text.contains("stale table"), "{text}");
    let section = text
        .split("<!-- audit-cli-reads:begin -->")
        .nth(1)
        .and_then(|t| t.split("<!-- audit-cli-reads:end -->").next())
        .expect("the markers stay");
    assert!(section.contains("Invented test record"), "{section}");
    assert!(section.contains("| cli | cli | 2 |"), "{section}");
    assert!(section.contains("| app | cli | 1 |"), "{section}");
    assert!(
        !section.contains("'x'") && !section.contains("query"),
        "counts only"
    );
}
