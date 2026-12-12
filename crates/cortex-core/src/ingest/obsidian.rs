//! Obsidian vaults (04 §15.10): a Markdown folder that contains `.obsidian/`. The vault's own
//! settings are honoured — "Excluded files" (`app.json`) and the daily-note folder and format
//! (`daily-notes.json`, or the Periodic Notes plugin). Everything else is the Markdown engine.

use super::markdown;
use super::text::FileOptions;
use super::{Parsed, Sniff};
use crate::error::Result;
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "obsidian";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise a vault: a folder with `.obsidian/` in it. With notes it is certain; an empty vault
/// is only a maybe.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    match markdown::folder_census(s) {
        (_, false) => None,
        (0, true) => Some(0.5),
        (_, true) => Some(0.95),
    }
}

/// Parse a vault with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse a vault with the hub's choices. The default answer to "Whose words are these?" is
/// `Mine` (04 §15.10).
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    if !path.join(".obsidian").is_dir() {
        return Err(crate::Error::Invalid(
            "not an Obsidian vault: no .obsidian folder".into(),
        ));
    }
    markdown::parse_tree(path, opts).map(|p| super::text::versioned(p, PARSER_VERSION))
}
