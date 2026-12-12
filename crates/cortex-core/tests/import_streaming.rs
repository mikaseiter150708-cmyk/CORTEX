//! spec/20 §3.2 "Import und Jobs streamen … nie die ganze Datei im Speicher", test 14: the export
//! importers hand their conversations on one at a time (`parse_each`), and what reaches the
//! record that way is exactly what the all-at-once form (`parse`) stores: the same records with
//! the same hashes in the same order, the same ledger entries, the same layers of a re-export.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "tests"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ingest::registry::{self, importers, ImportReport};
use cortex_core::ingest::{chatgpt_export, claude_export, gemini_takeout, Parsed};
use cortex_core::ledger::Ledger;
use cortex_core::{record, verify};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich, after every date in the fixtures

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

struct Env {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
        l.ensure_genesis(&w, "dev_TEST", None).unwrap();
    }
    Env {
        _dir: dir,
        db,
        clock,
    }
}

/// The import as it was before the streaming form: parse everything, then store it.
fn import_all_at_once(env: &Env, path: &Path, kind: &str) -> cortex_core::Result<ImportReport> {
    let imp = importers().iter().find(|i| i.kind == kind).unwrap();
    let parsed = (imp.parse)(path)?;
    let label: String = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT label FROM source_kinds WHERE kind = ?1",
            [kind],
            |r| r.get(0),
        )
        .unwrap();
    let source = {
        let w = env.db.writer();
        record::ensure_source(
            &w,
            kind,
            &label,
            Some(&path.to_string_lossy()),
            env.clock.now_ms(),
        )?
    };
    registry::store_parsed(&env.db, &env.clock, &source, kind, parsed, None)
}

/// Every row of a query as text, in its order.
fn rows(env: &Env, sql: &str) -> Vec<String> {
    let r = env.db.reader().unwrap();
    let mut st = r.prepare(sql).unwrap();
    let n = st.column_count();
    let out = st
        .query_map([], |row| {
            let mut cells = Vec::new();
            for i in 0..n {
                cells.push(match row.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => "∅".to_string(),
                    rusqlite::types::ValueRef::Integer(v) => v.to_string(),
                    rusqlite::types::ValueRef::Real(v) => v.to_string(),
                    rusqlite::types::ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                    rusqlite::types::ValueRef::Blob(b) => hex::encode(b),
                });
            }
            Ok(cells.join(" | "))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    out
}

/// What an import left in the record, without the parts that are random in every run (ids of
/// the form `<prefix>_<ULID>` and the salt of a ledger entry, which also make the literal ledger
/// head different for two imports of the same file).
struct State {
    /// Every record in the order it was written: its hash, where it stands, what it says.
    records: Vec<String>,
    /// Every ledger entry in its order, with the hash of the record it seals.
    ledger: Vec<String>,
    /// A hash chain over `ledger`: the head of the ledger without salts and ids.
    head: String,
    conversations: Vec<String>,
    versions: Vec<String>,
    aliases: Vec<String>,
    sources: Vec<String>,
}

fn state(env: &Env) -> State {
    let records = rows(
        env,
        "SELECT hex(r.hash), c.conv_key, r.external_id, r.position, r.branch, r.speaker, r.speaker_name, r.author,
                r.kind, r.text, r.claimed_at, r.sealed_at, r.local_day, r.is_current, r.version_no, r.ledger_seq,
                r.reaction, r.reaction_conf, r.reaction_by, r.meta
           FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id ORDER BY r.num",
    );
    let ledger = rows(
        env,
        "SELECT e.seq, e.op, e.object_type, e.author, e.actor, e.reaction, e.sealed_at, e.claimed_at,
                e.refers_to_seq, hex(r.hash), r.text
           FROM ledger_entries e LEFT JOIN records r ON r.id = e.record_id ORDER BY e.seq",
    );
    let mut head = [0_u8; 32];
    for line in &ledger {
        let mut h = Sha256::new();
        h.update(head);
        h.update(line.as_bytes());
        head = h.finalize().into();
    }
    State {
        records,
        ledger,
        head: hex::encode(head),
        conversations: rows(
            env,
            "SELECT conv_key, external_id, title, started_at, ended_at, model, message_count, hex(fp),
                    latest_version, meta
               FROM conversations ORDER BY id",
        ),
        versions: rows(
            env,
            "SELECT c.conv_key, v.version, v.title, v.message_count, hex(v.fp), v.new_count, v.changed_count,
                    v.absent_count, v.imported_at
               FROM conversation_versions v JOIN conversations c ON c.id = v.conversation_id ORDER BY c.id, v.version",
        ),
        aliases: rows(
            env,
            "SELECT hex(r.hash), a.external_id, a.claimed_at, a.seen_at
               FROM record_aliases a JOIN records r ON r.id = a.record_id ORDER BY r.num, a.seen_at, a.external_id",
        ),
        sources: rows(env, "SELECT kind, label, path_or_url FROM sources ORDER BY id"),
    }
}

fn assert_same(a: &State, b: &State, what: &str) {
    assert_eq!(a.records, b.records, "{what}: records");
    assert_eq!(a.ledger, b.ledger, "{what}: ledger entries");
    assert_eq!(a.head, b.head, "{what}: ledger head");
    assert_eq!(a.conversations, b.conversations, "{what}: conversations");
    assert_eq!(a.versions, b.versions, "{what}: layers of the export");
    assert_eq!(a.aliases, b.aliases, "{what}: aliases");
    assert_eq!(a.sources, b.sources, "{what}: sources");
}

fn ledger_ok(env: &Env) {
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

/// Import the same paths one after the other, once all at once and once streaming, and compare
/// the record after every step. Returns the number of records at the end.
fn both_ways(kind: &str, paths: &[&Path], what: &str) -> usize {
    let (old, new) = (env(), env());
    for (step, path) in paths.iter().enumerate() {
        let a = import_all_at_once(&old, path, kind);
        let b = registry::import_path(&new.db, &new.clock, path, Some(kind));
        match (a, b) {
            (Ok(a), Ok(b)) => assert_eq!(
                serde_json::to_value(&a).unwrap(),
                serde_json::to_value(&b).unwrap(),
                "{what}, step {step}: report"
            ),
            (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string(), "{what}, step {step}"),
            (a, b) => panic!("{what}, step {step}: {a:?} against {b:?}"),
        }
        assert_same(&state(&old), &state(&new), &format!("{what}, step {step}"));
    }
    ledger_ok(&old);
    ledger_ok(&new);
    state(&new).records.len()
}

fn collect(each: registry::ParseEach, path: &Path) -> cortex_core::Result<Vec<Parsed>> {
    let mut out = Vec::new();
    each(path, &mut |p| {
        out.push(p);
        Ok(())
    })?;
    Ok(out)
}

/// `parse_each` yields what `parse` yields: the same conversations, the same order, or the same
/// refusal.
fn same_parse(kind: &str, path: &Path) {
    let (all, each) = match kind {
        "chatgpt_export" => (
            chatgpt_export::parse(path),
            collect(chatgpt_export::parse_each, path),
        ),
        "claude_export" => (
            claude_export::parse(path),
            collect(claude_export::parse_each, path),
        ),
        _ => (
            gemini_takeout::parse(path),
            collect(gemini_takeout::parse_each, path),
        ),
    };
    match (all, each) {
        (Ok(a), Ok(b)) => {
            assert_eq!(a.len(), b.len(), "{}", path.display());
            for (x, y) in a.iter().zip(&b) {
                assert_eq!(format!("{x:?}"), format!("{y:?}"), "{}", path.display());
            }
        }
        (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string(), "{}", path.display()),
        (a, b) => panic!(
            "{}: {:?} against {:?}",
            path.display(),
            a.map(|v| v.len()),
            b.map(|v| v.len())
        ),
    }
}

fn unzip_to(archive: &Path, dir: &Path) {
    let mut z = zip::ZipArchive::new(std::fs::File::open(archive).unwrap()).unwrap();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let to = dir.join(f.name().unwrap().into_owned());
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).unwrap();
        std::fs::write(to, bytes).unwrap();
    }
}

fn entry(archive: &Path, name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(archive).unwrap()).unwrap();
    let mut bytes = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in entries {
        z.start_file(*name, opt).unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
}

/// A linear `ChatGPT` conversation of `turns` questions and answers.
fn chat(id: &str, created: f64, turns: usize, pad: usize) -> Value {
    let mut mapping = serde_json::Map::new();
    mapping.insert(
        "root".into(),
        json!({"id": "root", "parent": null, "children": [], "message": null}),
    );
    let mut parent = "root".to_string();
    for k in 0..turns * 2 {
        let node = format!("{id}-n{k}");
        let role = if k % 2 == 0 { "user" } else { "assistant" };
        mapping.insert(node.clone(), json!({
            "id": node, "parent": parent, "children": [],
            "message": {"id": node, "author": {"role": role}, "create_time": created + 10.0 * k as f64,
                        "content": {"content_type": "text", "parts": [format!("{role} {k} of {id} {}", "word ".repeat(pad))]},
                        "metadata": {}},
        }));
        parent = node;
    }
    json!({"title": format!("Talk {id}"), "create_time": created, "update_time": created + 500.0,
           "conversation_id": id, "id": id, "current_node": parent, "mapping": mapping})
}

#[test]
fn chatgpt_fixtures_store_the_same_all_at_once_and_streaming() {
    let dir = tempfile::tempdir().unwrap();
    let (v1, v2, cycle) = (
        fx("chatgpt_export/v1.zip"),
        fx("chatgpt_export/v2.zip"),
        fx("chatgpt_export/cycle.json"),
    );
    // the same exports as unpacked folders and as bare files
    let (d1, d2) = (dir.path().join("v1"), dir.path().join("v2"));
    unzip_to(&v1, &d1);
    unzip_to(&v2, &d2);
    let bare = dir.path().join("conversations.json");
    std::fs::write(&bare, entry(&v2, "conversations.json")).unwrap();
    for p in [&v1, &v2, &cycle, &d1, &d2, &bare] {
        same_parse("chatgpt_export", p);
    }
    assert!(both_ways("chatgpt_export", &[&v1], "v1.zip") > 0);
    assert!(both_ways("chatgpt_export", &[&cycle], "cycle.json") > 0);
    assert!(both_ways("chatgpt_export", &[&d1], "v1 as a folder") > 0);
    assert!(both_ways("chatgpt_export", &[&bare], "v2 as a bare file") > 0);
    // a newer copy after an older one (versions, messages and conversations that are gone), the
    // older one once more, and the same file twice
    both_ways("chatgpt_export", &[&v1, &v2, &v1, &v1], "v1, v2, v1, v1");
    both_ways("chatgpt_export", &[&d2, &v1, &v2], "v2 folder, v1, v2");
}

#[test]
fn claude_fixture_stores_the_same_all_at_once_and_streaming() {
    let dir = tempfile::tempdir().unwrap();
    let data = fx("claude_export/data.zip");
    let folder = dir.path().join("data");
    unzip_to(&data, &folder);
    let bare = dir.path().join("conversations.json");
    std::fs::write(&bare, entry(&data, "conversations.json")).unwrap();
    for p in [&data, &folder, &bare] {
        same_parse("claude_export", p);
    }
    assert!(both_ways("claude_export", &[&data], "data.zip") > 0);
    assert!(both_ways("claude_export", &[&folder], "data as a folder") > 0);
    assert!(both_ways("claude_export", &[&bare], "the chats alone") > 0);
    both_ways(
        "claude_export",
        &[&data, &bare, &data],
        "data.zip, chats alone, data.zip",
    );
}

#[test]
fn gemini_takeout_stores_the_same_all_at_once_and_streaming() {
    let dir = tempfile::tempdir().unwrap();
    let (folder, html) = (fx("gemini_takeout/Takeout"), fx("gemini_takeout/html"));
    let activity = folder.join("My Activity/Gemini Apps/MyActivity.json");
    let listed = std::fs::read(&activity).unwrap();
    let archive = dir.path().join("takeout.zip");
    write_zip(
        &archive,
        &[("Takeout/My Activity/Gemini Apps/MyActivity.json", &listed)],
    );
    // oldest first instead of newest first, entries of another product, one without a date, one
    // that is no entry, and a prefix the importer has to learn
    let mut entries: Vec<Value> = serde_json::from_slice(&listed).unwrap();
    entries.reverse();
    entries.insert(2, json!({"header": "Maps", "title": "Searched for a bakery", "time": "2026-03-15T08:00:00.000Z"}));
    entries.insert(
        4,
        json!({"header": "Gemini Apps", "title": "Prompted without a date", "time": "soon"}),
    );
    entries.insert(5, json!(17));
    let turned = dir.path().join("MyActivity.json");
    std::fs::write(&turned, serde_json::to_vec_pretty(&entries).unwrap()).unwrap();
    let learned: Vec<Value> = (0..12)
        .map(|k| {
            json!({"header": "Gemini Apps", "title": format!("Demandé : question {k}"),
                   "time": format!("2026-04-0{}T1{}:00:00.000Z", 1 + k / 6, k % 6),
                   "safeHtmlItem": [{"html": format!("<p>Réponse <b>{k}</b></p>")}]})
        })
        .collect();
    let french = dir.path().join("french");
    std::fs::create_dir_all(french.join("Takeout/Mon activité/Gemini Apps")).unwrap();
    std::fs::write(
        french.join("Takeout/Mon activité/Gemini Apps/MyActivity.json"),
        serde_json::to_vec(&learned).unwrap(),
    )
    .unwrap();
    let nothing = dir.path().join("nothing.json");
    std::fs::write(&nothing, b"[{\"header\": \"Gemini Apps\", \"title\": \"Used Gemini Apps\", \"time\": \"2026-03-15T08:00:00.000Z\"}]").unwrap();
    for (what, path, stores) in [
        ("the folder", &folder, true),
        ("the bare file", &activity, true),
        ("a ZIP", &archive, true),
        ("the HTML variant", &html, true),
        ("oldest first with damage", &turned, true),
        ("a learned prefix", &french, true),
        ("nothing to store", &nothing, false),
    ] {
        same_parse("gemini_takeout", path);
        let stored = both_ways("gemini_takeout", &[path], what);
        assert_eq!(stored > 0, stores, "{what}: {stored} records");
    }
    both_ways(
        "gemini_takeout",
        &[&archive, &turned, &archive],
        "the same Takeout three times",
    );
}

#[test]
fn any_order_in_the_file_split_exports_and_damage_come_out_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let t = 1_772_000_000.0;
    // neither oldest first nor newest first, two with the same time, one without a time
    let mut convs: Vec<Value> = [5, 1, 9, 3, 3, 7, 0, 8, 2, 6, 4, 11, 10]
        .iter()
        .enumerate()
        .map(|(k, &at)| {
            chat(
                &format!("c{k}"),
                t + 1000.0 * f64::from(at),
                1 + k % 4,
                20 * k,
            )
        })
        .collect();
    convs[6].as_object_mut().unwrap().remove("create_time");
    let text = |v: &[Value]| serde_json::to_vec_pretty(&v).unwrap();
    let mut cases: Vec<(String, PathBuf)> = Vec::new();
    let mut put = |name: &str, entries: &[(&str, &[u8])]| {
        let zip_path = dir.path().join(format!("{name}.zip"));
        write_zip(&zip_path, entries);
        let folder = dir.path().join(name);
        for (file, body) in entries {
            let to = folder.join(file);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, body).unwrap();
        }
        cases.push((format!("{name} (ZIP)"), zip_path));
        cases.push((format!("{name} (folder)"), folder));
    };
    put("mixed", &[("conversations.json", &text(&convs))]);
    let mut newest_first = convs.clone();
    newest_first.sort_by(|a, b| {
        b["create_time"]
            .as_f64()
            .partial_cmp(&a["create_time"].as_f64())
            .unwrap()
    });
    put(
        "newest-first",
        &[("export/conversations.json", &text(&newest_first))],
    );
    let mut oldest_first = newest_first.clone();
    oldest_first.reverse();
    put(
        "oldest-first",
        &[("conversations.json", &text(&oldest_first))],
    );
    // an export split into parts
    put(
        "split",
        &[
            ("conversations-001.json", &text(&convs[..4])),
            ("conversations-002.json", &text(&convs[4..9])),
            ("conversations-003.json", &text(&convs[9..])),
        ],
    );
    // damage: something that is no conversation, a cycle, and a file cut off in the middle
    let mut damaged = convs.clone();
    damaged.insert(2, json!({"title": "no mapping"}));
    damaged.insert(5, json!("not even an object"));
    let node = |k: usize| format!("c7-n{k}");
    damaged[9]["mapping"][node(0)]["parent"] = json!(node(1));
    let whole = text(&damaged);
    let cut = &whole[..whole.len() * 3 / 4];
    put("damaged", &[("conversations.json", &whole)]);
    put("cut-off", &[("conversations.json", cut)]);
    put(
        "second-part-broken",
        &[
            ("conversations-001.json", &text(&convs[..6])),
            ("conversations-002.json", b"{\"not\": \"a list\"}"),
        ],
    );
    // nothing that could be imported: refused before anything is written
    put("empty-list", &[("conversations.json", b"[]")]);
    put("no-list", &[("conversations.json", b"{\"mapping\": {}}")]);
    put(
        "only-damage",
        &[("conversations.json", b"[{\"title\": \"no mapping\"}, 3]")],
    );
    for (what, path) in &cases {
        same_parse("chatgpt_export", path);
        let stored = both_ways("chatgpt_export", &[path], what);
        let refused = ["empty-list", "no-list", "only-damage", "second-part-broken"]
            .iter()
            .any(|n| what.starts_with(n));
        assert_eq!(stored == 0, refused, "{what}: {stored} records");
    }
    // an export that cannot be read leaves no source behind, as before
    let e = env();
    let bad = &cases.iter().find(|(w, _)| w == "no-list (ZIP)").unwrap().1;
    assert!(registry::import_path(&e.db, &e.clock, bad, Some("chatgpt_export")).is_err());
    assert_eq!(state(&e).sources.len(), 0);
}

#[test]
fn streaming_hands_on_one_conversation_at_a_time() {
    // every conversation is written before the next one is parsed: the record already holds the
    // earlier ones when a later one arrives
    let dir = tempfile::tempdir().unwrap();
    let convs: Vec<Value> = (0..6)
        .map(|k| {
            chat(
                &format!("s{k}"),
                1_772_000_000.0 - 100.0 * f64::from(k),
                2,
                3,
            )
        })
        .collect();
    let path = dir.path().join("export.zip");
    write_zip(
        &path,
        &[("conversations.json", &serde_json::to_vec(&convs).unwrap())],
    );
    let e = env();
    let mut storing: Option<registry::Storing<'_>> = None;
    let mut seen = Vec::new();
    chatgpt_export::parse_each(&path, &mut |p| {
        let before: i64 =
            e.db.reader()?
                .query_row("SELECT count(*) FROM conversations", [], |r| r.get(0))?;
        seen.push((p.conv.external_id.clone(), before));
        if storing.is_none() {
            let src = {
                let w = e.db.writer();
                record::ensure_source(&w, "chatgpt_export", "ChatGPT", None, e.clock.now_ms())?
            };
            storing = Some(registry::Storing::new(
                &e.db,
                &e.clock,
                &src,
                "chatgpt_export",
                None,
            )?);
        }
        storing.as_mut().unwrap().push(p)
    })
    .unwrap();
    let report = storing.unwrap().finish().unwrap();
    assert_eq!(report.conversations, 6);
    // oldest first (the file has the newest first), each one after the ones before it were stored
    let want: Vec<(String, i64)> = (0..6).map(|k| (format!("s{}", 5 - k), k)).collect();
    assert_eq!(seen, want);
}
