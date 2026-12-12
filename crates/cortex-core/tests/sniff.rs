//! `Sniff::of` looks at a candidate without reading it whole (04 §1.2).
use cortex_core::ingest::Sniff;
use std::path::Path;

fn fx(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

#[test]
fn zip_lists_entries_without_unpacking() {
    let s = Sniff::of(&fx("chatgpt_export/v1.zip")).expect("sniff");
    assert_eq!(s.name, "v1.zip");
    assert!(s.size > 0);
    assert!(s.head.starts_with(b"PK"));
    assert!(
        s.zip_entries
            .iter()
            .any(|(n, _)| n.ends_with("conversations.json")),
        "{:?}",
        s.zip_entries
    );
    assert_eq!(s.dir_entries.len(), 0);
}

#[test]
fn folder_lists_relative_entries() {
    let s = Sniff::of(&fx("obsidian/vault")).expect("sniff");
    assert_eq!(s.size, 0);
    assert_eq!(s.head.len(), 0);
    assert_ne!(s.dir_entries.len(), 0);
    assert!(s.dir_entries.iter().all(|e| !e.starts_with('/')));
}

#[test]
fn plain_file_gives_its_head() {
    let s = Sniff::of(&fx("kindle/My Clippings.txt")).expect("sniff");
    assert!((1..=64 * 1024).contains(&s.head.len()));
    assert_eq!(s.zip_entries.len(), 0);
}
