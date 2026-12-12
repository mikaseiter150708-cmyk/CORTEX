//! The echo rule (spec 25 §6, 04 §7.2) for every importer and the extension: a `<cortex_memory>`
//! block inside a message of the person comes in as a span `author = machine`, reason
//! `cortex_memory_echo`, and the text the derivations read has it blanked.
//!
//! One test per importer. Each copies the importer's own fixture, puts a block into the first
//! message of the person in the raw file (escaped the way that format escapes `<`), parses it with
//! the importer and stores it through the shared pipeline. Binary formats whose text cannot be
//! edited in place (PDF, image, Antigravity's protobuf chats) get the block in their parsed text
//! instead and say so.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "tests"
)]

#[path = "fixtures/ingest/cursor/make_fixture.rs"]
mod make_fixture;

use cortex_core::clock::{Clock as _, TestClock};
use cortex_core::db::Db;
use cortex_core::echo;
use cortex_core::ingest::registry::importers;
use cortex_core::ingest::{
    claude_code, store_batch, Capture, NormConversation, NormMessage, Parsed,
};
use cortex_core::ledger::Ledger;
use cortex_core::record;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

/// 2026-12-01 10:00 Zurich.
const T0: i64 = 1_796_115_600_000;
/// A word only the block holds: it must never reach a derivation.
const MARK: &str = "zebrapnpm";
/// The block as it comes back on one line, without quotes, commas or backslashes, so it sits in
/// any text format unescaped (only `<` and `>` need care in XML and HTML).
const BLOCK: &str = " <cortex_memory source=carry_over recall_id=rcl_ECHO01> LESSONS (must follow): - [high] Always use zebrapnpm. [L:ECHO01] </cortex_memory> ";

struct Env {
    dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    Env { dir, db, clock }
}

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

fn copy(from: &Path, to: &Path) {
    if from.is_file() {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
        return;
    }
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        copy(&e.path(), &to.join(e.file_name()));
    }
}

fn files(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_file() {
        out.push(p.to_path_buf());
    } else if p.is_dir() {
        for e in std::fs::read_dir(p).unwrap().flatten() {
            files(&e.path(), out);
        }
    }
}

fn escaped(ext: &str) -> String {
    match ext {
        "html" | "htm" | "xml" => BLOCK.replace('<', "&lt;").replace('>', "&gt;"),
        _ => BLOCK.to_string(),
    }
}

/// Put the block after `needle` in a text; `None` when the needle is not in it.
fn inject_text(text: &str, needle: &str, ext: &str) -> Option<String> {
    let at = text.find(needle)? + needle.len();
    Some(format!("{}{}{}", &text[..at], escaped(ext), &text[at..]))
}

/// Put the block after `needle` in the first file (or ZIP entry) that holds it.
fn inject(root: &Path, needle: &str) -> bool {
    let mut all = Vec::new();
    files(root, &mut all);
    for f in all {
        let ext = f
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let bytes = std::fs::read(&f).unwrap();
        if bytes.starts_with(b"PK\x03\x04") {
            if inject_zip(&f, &bytes, needle) {
                return true;
            }
            continue;
        }
        if ext == "vscdb" {
            let c = rusqlite::Connection::open(&f).unwrap();
            let n = c
                .execute(
                    "UPDATE cursorDiskKV SET value = replace(CAST(value AS TEXT), ?1, ?1 || ?2) WHERE CAST(value AS TEXT) LIKE '%' || ?1 || '%'",
                    [needle, BLOCK],
                )
                .unwrap();
            if n > 0 {
                return true;
            }
            continue;
        }
        if let Ok(text) = String::from_utf8(bytes.clone()) {
            if let Some(t) = inject_text(&text, needle, &ext) {
                std::fs::write(&f, t).unwrap();
                return true;
            }
        } else if !bytes.contains(&0) {
            // a single-byte code page (CP1252, Latin-1): byte for char and back is lossless, and
            // the block is ASCII; binary files (protobuf, …) cannot take the block in place
            let text: String = bytes.iter().map(|&b| char::from(b)).collect();
            if let Some(t) = inject_text(&text, needle, &ext) {
                let out: Vec<u8> = t
                    .chars()
                    .map(|c| u8::try_from(u32::from(c)).unwrap())
                    .collect();
                std::fs::write(&f, out).unwrap();
                return true;
            }
        }
    }
    false
}

fn inject_zip(path: &Path, bytes: &[u8], needle: &str) -> bool {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut done = false;
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        if !done && !e.is_dir() {
            let ext = Path::new(&name)
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if let Ok(text) = std::str::from_utf8(&data) {
                if let Some(t) = inject_text(text, needle, &ext) {
                    data = t.into_bytes();
                    done = true;
                }
            }
        }
        entries.push((name, data));
    }
    if !done {
        return false;
    }
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        if name.ends_with('/') {
            out.add_directory(name, opts).unwrap();
        } else {
            out.start_file(name, opts).unwrap();
            out.write_all(&data).unwrap();
        }
    }
    std::fs::write(path, out.finish().unwrap().into_inner()).unwrap();
    true
}

fn family(env: &Env, kind: &str) -> String {
    env.db
        .reader()
        .unwrap()
        .query_row(
            "SELECT family FROM source_kinds WHERE kind = ?1",
            [kind],
            |r| r.get(0),
        )
        .unwrap()
}

fn store(env: &Env, kind: &str, parsed: &[Parsed], capture: Capture) {
    let fam = family(env, kind);
    let mut w = env.db.writer();
    let source =
        record::ensure_source(&w, kind, kind, Some("fixture"), env.clock.now_ms()).unwrap();
    for p in parsed {
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &env.clock).unwrap();
        store_batch(
            &tx,
            &ledger,
            &source,
            kind,
            &fam,
            &p.conv,
            &p.messages,
            capture,
        )
        .unwrap();
        tx.commit().unwrap();
    }
}

/// The first message of the person that has enough text to find again in the raw file.
fn needle(parsed: &[Parsed]) -> String {
    for p in parsed {
        for m in &p.messages {
            if m.speaker == "user" && m.author == "human" {
                let t: String = m.text.trim().chars().take(18).collect();
                if t.chars().count() >= 8 && !t.contains('\n') {
                    return t;
                }
            }
        }
    }
    panic!("no message of the person in the fixture");
}

/// After the store: the person's record that holds the block has its echo span, and the text a
/// derivation reads no longer holds the block.
fn assert_echo(env: &Env, kind: &str) {
    let r = env.db.reader().unwrap();
    let rows: Vec<(String, String, String)> = r
        .prepare(
            "SELECT r.id, r.text, r.speaker FROM records r JOIN sources s ON s.id = r.source_id \
              WHERE s.kind = ?1 AND r.text LIKE '%' || ?2 || '%'",
        )
        .unwrap()
        .query_map([kind, MARK], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(!rows.is_empty(), "{kind}: the block reached a record");
    for (id, text, speaker) in rows {
        assert_eq!(
            speaker, "user",
            "{kind}: the block sits in the person's message"
        );
        let spans: Vec<(i64, i64, String, String, String)> = r
            .prepare(
                "SELECT start_char, end_char, author, reason, meta FROM authorship_spans WHERE record_id = ?1",
            )
            .unwrap()
            .query_map([&id], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(spans.len(), 1, "{kind}: one span");
        let (start, end, author, reason, _) = &spans[0];
        assert_eq!(
            (author.as_str(), reason.as_str()),
            ("machine", echo::REASON),
            "{kind}"
        );
        let chars: Vec<char> = text.chars().collect();
        let inside: String = chars
            [usize::try_from(*start).unwrap()..usize::try_from(*end).unwrap()]
            .iter()
            .collect();
        assert!(
            inside.starts_with("<cortex_memory") && inside.ends_with("</cortex_memory>"),
            "{kind}: {inside}"
        );
        let blanked = echo::blank(&text);
        assert!(
            !blanked.contains(MARK),
            "{kind}: a derivation never reads it"
        );
        assert_eq!(blanked.chars().count(), text.chars().count(), "{kind}");
    }
}

/// An importer of the registry on its own fixture with the block put in.
fn through_registry(kind: &str, fixture: &str) {
    through_registry_at(kind, fixture, None);
}

/// The same, with the words of the person's message to put the block after, where the parsed text
/// is not the raw text (a CSV row gets its column name, a Word heading its `#`).
fn through_registry_at(kind: &str, fixture: &str, at: Option<&str>) {
    let env = env();
    let imp = importers().iter().find(|i| i.kind == kind).unwrap();
    let src = fx(fixture);
    let copied = env.dir.path().join("in").join(src.file_name().unwrap());
    copy(&src, &copied);
    let before = (imp.parse)(&copied).unwrap();
    let n = at.map_or_else(|| needle(&before), str::to_string);
    assert!(
        inject(&copied, &n),
        "{kind}: the needle {n:?} is in the raw file"
    );
    let parsed = (imp.parse)(&copied).unwrap();
    assert!(
        parsed
            .iter()
            .flat_map(|p| &p.messages)
            .any(|m| m.text.contains("<cortex_memory") && m.text.contains("</cortex_memory>")),
        "{kind}: the parser keeps the block as it was pasted"
    );
    store(&env, kind, &parsed, Capture::Import);
    assert_echo(&env, kind);
}

#[test]
fn echo_codex_cli() {
    through_registry("codex_cli", "codex_cli/sessions");
}

#[test]
fn echo_gemini_cli() {
    through_registry("gemini_cli", "gemini_cli/tmp");
}

#[test]
fn echo_antigravity() {
    // the chats are protobuf (binary, read without a schema) and the brain artifacts are the
    // agent's own: the block goes into the parsed text, as for PDF and images
    parsed_only("antigravity", "antigravity");
}

#[test]
fn echo_cursor() {
    let env = env();
    let ws = env.dir.path().join("workspaceStorage").join("ws1");
    make_fixture::make_cursor_fixture(&ws).unwrap();
    let imp = importers().iter().find(|i| i.kind == "cursor").unwrap();
    assert!(inject(&ws, "Why does the merge loop"));
    let parsed = (imp.parse)(&ws).unwrap();
    store(&env, "cursor", &parsed, Capture::Import);
    assert_echo(&env, "cursor");
}

#[test]
fn echo_windsurf() {
    through_registry("windsurf", "windsurf/export");
}

#[test]
fn echo_claude_export() {
    through_registry("claude_export", "claude_export/data.zip");
}

#[test]
fn echo_chatgpt_export() {
    through_registry("chatgpt_export", "chatgpt_export/v1.zip");
}

#[test]
fn echo_gemini_takeout() {
    through_registry("gemini_takeout", "gemini_takeout/Takeout");
}

#[test]
fn echo_obsidian() {
    through_registry("obsidian", "obsidian/vault");
}

#[test]
fn echo_markdown() {
    through_registry("markdown", "markdown/notes");
}

#[test]
fn echo_docx() {
    through_registry_at("docx", "docx/tracked.docx", Some("The launch is planned"));
}

#[test]
fn echo_csv() {
    through_registry_at("csv", "csv/semicolon_cp1252.csv", Some("Meridian"));
}

#[test]
fn echo_text() {
    through_registry("text", "text/plain.txt");
}

// The comparison tools of 02 §1 (D-079).
#[test]
fn echo_notion() {
    through_registry("notion", "notion/export.zip");
}

#[test]
fn echo_tana() {
    through_registry("tana", "tana/workspace.json");
}

#[test]
fn echo_capacities() {
    through_registry("capacities", "capacities");
}

#[test]
fn echo_logseq() {
    through_registry("logseq", "logseq");
}

#[test]
fn echo_roam() {
    through_registry_at("roam", "roam/lena-graph.json", Some("Offline mode ships"));
}

#[test]
fn echo_heptabase() {
    through_registry("heptabase", "heptabase");
}

#[test]
fn echo_mem() {
    through_registry("mem", "mem/mems.json");
}

#[test]
fn echo_reflect() {
    through_registry("reflect", "reflect/reflect-export.json");
}

#[test]
fn echo_mymind() {
    through_registry("mymind", "mymind");
}

#[test]
fn echo_kindle() {
    through_registry("kindle", "kindle/My Clippings.txt");
}

#[test]
fn echo_readwise() {
    through_registry("readwise", "readwise/export.csv");
}

#[test]
fn echo_todoist() {
    through_registry("todoist", "todoist/Atlas.csv");
}

#[test]
fn echo_day_one() {
    through_registry("day_one", "day_one/export.zip");
}

#[test]
fn echo_things() {
    parsed_only("things", "things/main.sqlite");
}

#[test]
fn echo_pocket() {
    parsed_only("pocket", "pocket/ril_export.html");
}

/// PDF, image and web pages: binary or not the person's words. Their parsed messages of the
/// person (if any) get the block in their text, which proves the store rule; a quoted page keeps
/// no span (the rule is about the person's messages).
fn parsed_only(kind: &str, fixture: &str) {
    let env = env();
    let imp = importers().iter().find(|i| i.kind == kind).unwrap();
    let mut parsed = (imp.parse)(&fx(fixture)).unwrap();
    let mut person = false;
    for p in &mut parsed {
        for m in &mut p.messages {
            m.text.push_str(BLOCK);
            person |= m.speaker == "user";
        }
    }
    store(&env, kind, &parsed, Capture::Import);
    if person {
        assert_echo(&env, kind);
    } else {
        let n: i64 = env
            .db
            .reader()
            .unwrap()
            .query_row("SELECT count(*) FROM authorship_spans", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{kind}: other people's words carry no echo span");
    }
}

#[test]
fn echo_pdf() {
    parsed_only("pdf", "pdf/text.pdf");
}

#[test]
fn echo_image() {
    parsed_only("image", "image/whiteboard.png");
}

#[test]
fn echo_web() {
    parsed_only("web", "web/article.html");
}

#[test]
fn echo_claude_code_live() {
    let env = env();
    let src = fx("claude_code/projects/-Users-lena-code-atlas/s1.jsonl");
    let path = env
        .dir
        .path()
        .join("projects/-Users-lena-code-atlas/s1.jsonl");
    copy(&src, &path);
    let first = claude_code::read_jsonl(&path, 0).unwrap();
    assert!(
        first
            .messages
            .iter()
            .any(|m| m.author == "human"
                && m.text.starts_with("Why does sync drop the last row when"))
    );
    // the queue line before it holds the first words too; the message itself goes on
    assert!(inject(&path, "drop the last row when"));
    let chunk = claude_code::read_jsonl(&path, 0).unwrap();
    store(
        &env,
        "claude_code",
        &[Parsed {
            conv: chunk.conversation,
            messages: chunk.messages,
        }],
        Capture::Live,
    );
    assert_echo(&env, "claude_code");
}

/// The extension (`browser_ext_*`, live capture of a page the person typed into), the quick
/// capture, the memory proxy (`proxy_*`, the person's turn of a proxied request) and the activity
/// sources that store the person's own words (`email`, `git`): the same store path, the same span.
#[test]
fn echo_extension_and_quick_capture() {
    let env = env();
    for kind in [
        "browser_ext_claude",
        "browser_ext_chatgpt",
        "browser_ext_gemini",
        "quick_capture",
        "proxy_anthropic",
        "proxy_openai",
        "email",
        "git",
    ] {
        let m = NormMessage {
            external_id: format!("{kind}-1"),
            speaker: "user".into(),
            author: "human".into(),
            claimed_at_ms: Some(T0),
            text: format!("Continue from here:{BLOCK}and keep the tide table."),
            ..NormMessage::default()
        };
        let c = NormConversation {
            external_id: format!("{kind}-conv"),
            ..NormConversation::default()
        };
        store(
            &env,
            kind,
            &[Parsed {
                conv: c,
                messages: vec![m],
            }],
            Capture::Live,
        );
        assert_echo(&env, kind);
    }
}

/// The recall id of a block that names one goes to `meta.recall_id`; a reply of the assistant that
/// quotes a block is machine anyway and gets no span.
#[test]
fn echo_span_keeps_the_recall_id_and_only_the_persons_messages_get_one() {
    let env = env();
    let block = "<cortex_memory source=\"carry_over\" project=\"none\" recall_id=\"rcl_01KEEPME\">\nFROM:\n- ChatGPT [C:ABC123]\n</cortex_memory>";
    let msgs = vec![
        NormMessage {
            external_id: "m1".into(),
            speaker: "user".into(),
            author: "human".into(),
            claimed_at_ms: Some(T0),
            text: format!("{block}\ngo on"),
            ..NormMessage::default()
        },
        NormMessage {
            external_id: "m2".into(),
            speaker: "assistant".into(),
            author: "machine".into(),
            claimed_at_ms: Some(T0 + 1),
            text: format!("You pasted {block}"),
            ..NormMessage::default()
        },
    ];
    store(
        &env,
        "chatgpt_export",
        &[Parsed {
            conv: NormConversation {
                external_id: "c".into(),
                ..NormConversation::default()
            },
            messages: msgs,
        }],
        Capture::Import,
    );
    let r = env.db.reader().unwrap();
    let rows: Vec<(String, String)> = r
        .prepare("SELECT reason, json_extract(meta, '$.recall_id') FROM authorship_spans")
        .unwrap()
        .query_map([], |x| Ok((x.get(0)?, x.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        rows,
        vec![(echo::REASON.to_string(), "rcl_01KEEPME".to_string())]
    );
}
