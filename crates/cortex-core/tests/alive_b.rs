//! Phase 6 "alive", items 5, 6, 8, 11: quick capture with the daily note (04 §15.31, 08 §5.13), the
//! write editor (08 §5.14), looking back (08 §5.18) and the energy estimates (12 §3). Invented data.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "tests"
)]

mod views_common;

use cortex_core::alive::capture::{self, Transcriber};
use cortex_core::alive::{energy, lookback, write};
use cortex_core::clock::Clock as _;
use cortex_core::ids::new_id;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::{record, verify};
use rusqlite::params;
use serde_json::json;
use std::path::Path;
use views_common::{world, World, T0};

const DAY: i64 = 86_400_000;

fn ledger_ok(w: &World) {
    let c = w.db.writer();
    let l = Ledger::load(&c, &w.clock).unwrap();
    assert_eq!(verify::verify(&c, &l, true).unwrap().result(), "ok");
}

// ------------------------------------------------------------------ capture

#[test]
fn quick_capture_seals_entries_and_fills_the_daily_note_in_the_vault() {
    let w = world();
    let vault = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(vault.path().join(".obsidian")).unwrap();
    std::fs::write(
        vault.path().join(".obsidian/daily-notes.json"),
        r#"{"folder":"Journal","format":"YYYY-MM-DD"}"#,
    )
    .unwrap();
    let out = w.write(|tx, l| {
        let a = capture::capture(
            tx,
            l,
            Some(vault.path()),
            "Call the printer about the poster",
        )
        .unwrap();
        let b = capture::capture(tx, l, Some(vault.path()), "note Buy milk").unwrap();
        let c = capture::capture(tx, l, Some(vault.path()), "note Water the basil").unwrap();
        let d = capture::capture(tx, l, Some(vault.path()), "new note Pricing ideas").unwrap();
        (a, b, c, d)
    });
    let (a, b, c, d) = out;
    assert_eq!(a.kind, "entry");
    assert!(a.confirmation.starts_with("Sealed · "));
    assert_eq!(b.kind, "daily");
    assert_eq!(b.note_id, c.note_id, "one daily note per day");
    let file = vault.path().join("Journal/2026-12-03.md");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("Buy milk\n") && text.contains("Water the basil\n"),
        "{text}"
    );
    assert_eq!(b.file.as_deref(), Some("Journal/2026-12-03.md"));
    // each line is a human record, live, verified
    let r = w.db.reader().unwrap();
    let (n, human, verified): (i64, i64, i64) = r
        .query_row(
            "SELECT count(*), sum(author = 'human'), sum(verified) FROM records WHERE source_id IN \
               (SELECT id FROM sources WHERE kind = 'quick_capture')",
            [],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .unwrap();
    assert_eq!((n, human, verified), (3, 3, 3));
    // the daily note has two versions, each pointing to the entry that sealed its words
    let versions: Vec<(i64, i64)> = r
        .prepare(
            "SELECT version, ledger_seq FROM note_versions WHERE note_id = ?1 ORDER BY version",
        )
        .unwrap()
        .query_map([b.note_id.as_ref().unwrap()], |x| {
            Ok((x.get(0)?, x.get(1)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].1, i64::try_from(b.ledger_seq.unwrap()).unwrap());
    assert_eq!(versions[1].1, i64::try_from(c.ledger_seq.unwrap()).unwrap());
    // the file's hash is remembered, so the vault watcher sees the change as CORTEX's own
    let hash: Option<Vec<u8>> = r
        .query_row(
            "SELECT file_hash FROM notes WHERE id = ?1",
            [b.note_id.as_ref().unwrap()],
            |x| x.get(0),
        )
        .unwrap();
    assert!(hash.is_some());
    assert_eq!(d.kind, "new_note");
    let title: String = r
        .query_row(
            "SELECT title FROM notes WHERE id = ?1",
            [d.note_id.as_ref().unwrap()],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(title, "Pricing ideas");
    drop(r);
    // empty lines are refused, nothing is stored
    w.write(|tx, l| {
        assert!(capture::capture(tx, l, None, "   ").is_err());
        assert!(capture::capture(tx, l, None, "new note ").is_err());
    });
    ledger_ok(&w);
}

struct Scripted(&'static str);
impl Transcriber for Scripted {
    #[allow(clippy::unnecessary_literal_bound, reason = "the trait's signature")]
    fn model(&self) -> &str {
        "ggml-base"
    }
    fn transcribe(&self, _wav: &Path) -> cortex_core::Result<String> {
        Ok(self.0.to_string())
    }
}

#[test]
fn a_voice_capture_seals_the_recording_first_and_the_words_point_to_it() {
    let w = world();
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("cap.wav");
    std::fs::write(&wav, b"RIFF....WAVEfmt invented audio").unwrap();
    let out = w.write(|tx, l| {
        capture::capture_voice(tx, l, &wav, Some(&Scripted("Remember the poster deadline")))
            .unwrap()
    });
    let r = w.db.reader().unwrap();
    let (text, meta): (String, String) = r
        .query_row(
            "SELECT text, meta FROM records WHERE id = ?1",
            [out.record_id.as_ref().unwrap()],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap();
    assert_eq!(text, "Remember the poster deadline");
    let meta: serde_json::Value = serde_json::from_str(&meta).unwrap();
    let audio_id = meta["audio_of"].as_str().unwrap().to_string();
    let audio_meta: String = r
        .query_row("SELECT meta FROM records WHERE id = ?1", [&audio_id], |x| {
            x.get(0)
        })
        .unwrap();
    assert!(audio_meta.contains("sha256"));
    drop(r);
    // silence words become "[no speech]"; without a transcriber only the recording is sealed
    std::fs::write(&wav, b"RIFF....WAVEfmt other audio").unwrap();
    let silent = w.write(|tx, l| {
        capture::capture_voice(tx, l, &wav, Some(&Scripted("Thank you for watching."))).unwrap()
    });
    let t: String = w.one(&format!(
        "SELECT text FROM records WHERE id = '{}'",
        silent.record_id.unwrap()
    ));
    assert_eq!(t, "[no speech]");
    std::fs::write(&wav, b"RIFF....WAVEfmt third audio").unwrap();
    let only = w.write(|tx, l| capture::capture_voice(tx, l, &wav, None).unwrap());
    assert!(only.record_id.is_some());
    ledger_ok(&w);
}

// ------------------------------------------------------------------ write editor

#[test]
fn the_editor_saves_versions_links_and_refuses_to_overwrite_a_changed_file() {
    let w = world();
    let vault = tempfile::tempdir().unwrap();
    let (pricing, story) = w.write(|tx, l| {
        let a = write::create(tx, l, "Pricing", "Per seat.", T0).unwrap();
        let b = write::create(tx, l, "Story", "", T0).unwrap();
        (
            a["id"].as_str().unwrap().to_string(),
            b["id"].as_str().unwrap().to_string(),
        )
    });
    // save with a link: version 2, sealed amend, file written, link made
    let saved = w.write(|tx, l| {
        write::save(
            tx,
            l,
            Some(vault.path()),
            &story,
            "Story",
            "It starts with [[Pricing]].",
            1,
            false,
            T0,
        )
        .unwrap()
    });
    let write::Saved::Saved {
        version,
        ledger_seq,
        file,
    } = saved
    else {
        panic!("saved")
    };
    assert_eq!(version, 2);
    assert!(ledger_seq > 0);
    let file = file.unwrap();
    assert!(std::fs::read_to_string(vault.path().join(&file))
        .unwrap()
        .contains("[[Pricing]]"));
    let links: i64 = w.one(&format!(
        "SELECT count(*) FROM links WHERE from_id = '{story}' AND to_id = '{pricing}' AND origin = 'wikilink'"
    ));
    assert_eq!(links, 1);
    // an editor that opened version 1 is told the note moved on
    let stale = w.write(|tx, l| {
        write::save(
            tx,
            l,
            Some(vault.path()),
            &story,
            "Story",
            "Other words.",
            1,
            false,
            T0,
        )
        .unwrap()
    });
    assert!(matches!(stale, write::Saved::Conflict { ref from, .. } if from == "cortex"));
    // the file was changed in Obsidian: "This note changed outside cortex."
    let full = vault.path().join(&file);
    let mut t = std::fs::read_to_string(&full).unwrap();
    t.push_str("Added in Obsidian.\n");
    std::fs::write(&full, t).unwrap();
    let outside = w.write(|tx, l| {
        write::save(
            tx,
            l,
            Some(vault.path()),
            &story,
            "Story",
            "Mine.",
            2,
            false,
            T0,
        )
        .unwrap()
    });
    match outside {
        write::Saved::Conflict { from, theirs, .. } => {
            assert_eq!(from, "file");
            assert!(theirs.contains("Added in Obsidian."));
        }
        other => panic!("expected a conflict, got {other:?}"),
    }
    // "Keep mine"
    let kept = w.write(|tx, l| {
        write::save(
            tx,
            l,
            Some(vault.path()),
            &story,
            "Story",
            "Mine, no link.",
            2,
            true,
            T0,
        )
        .unwrap()
    });
    assert!(matches!(kept, write::Saved::Saved { version: 3, .. }));
    let links: i64 = w.one(&format!(
        "SELECT count(*) FROM links WHERE from_id = '{story}'"
    ));
    assert_eq!(links, 0, "the link follows the text");
    // same text again: unchanged; title only: a version of its own
    let same = w.write(|tx, l| {
        write::save(tx, l, None, &story, "Story", "Mine, no link.", 3, false, T0).unwrap()
    });
    assert!(matches!(same, write::Saved::Unchanged { version: 3 }));
    let titled = w.write(|tx, l| {
        write::save(
            tx,
            l,
            None,
            &story,
            "A story",
            "Mine, no link.",
            3,
            false,
            T0,
        )
        .unwrap()
    });
    assert!(matches!(titled, write::Saved::Saved { version: 4, .. }));
    let r = w.db.reader().unwrap();
    let vs = write::versions(&r, &story).unwrap();
    assert_eq!(vs.len(), 4);
    assert_eq!(vs[0]["title"], json!("A story"));
    assert_eq!(
        write::version(&r, &story, 2).unwrap().unwrap()["body"],
        json!("It starts with [[Pricing]].")
    );
    // `[[` suggestions: prefix first
    let s = write::link_suggestions(&r, "pri", 5).unwrap();
    assert_eq!(s[0]["id"], json!(pricing));
    assert_eq!(write::open(&r, &story).unwrap()["version"], json!(4));
    drop(r);
    ledger_ok(&w);
}

// ------------------------------------------------------------------ looking back

fn folder(w: &World, name: &str) -> String {
    let id = new_id("fld");
    w.db.writer()
        .execute(
            "INSERT INTO folders(id, name, origin, created_by, created_at, updated_at) VALUES (?1, ?2, 'user', 'user', ?3, ?3)",
            params![id, name, T0],
        )
        .unwrap();
    id
}

/// One conversation per topic, filed in a folder of that name, with human records at given times.
fn topic(w: &World, name: &str, times: &[i64]) {
    topic_said(w, name, times, None);
}

/// As `topic`, every record with the same `text` when given (a line the person repeats).
fn topic_said(w: &World, name: &str, times: &[i64], said: Option<&str>) {
    let f = folder(w, name);
    let messages: Vec<NormMessage> = times
        .iter()
        .enumerate()
        .map(|(i, t)| NormMessage {
            external_id: format!("{name}-{i}"),
            speaker: "user".into(),
            author: "human".into(),
            claimed_at_ms: Some(*t),
            text: said.map_or_else(
                || format!("{name} thought number {i} written down"),
                str::to_string,
            ),
            ..NormMessage::default()
        })
        .collect();
    let conv = NormConversation {
        external_id: name.to_string(),
        title: Some(name.to_string()),
        ..NormConversation::default()
    };
    let conv_id = w.write(|tx, l| {
        let src = record::ensure_source(tx, "claude_code", "claude_code", Some("claude_code"), T0)
            .unwrap();
        ingest::store_batch(
            tx,
            l,
            &src,
            "claude_code",
            "claude_code",
            &conv,
            &messages,
            Capture::Import,
        )
        .unwrap();
        tx.query_row(
            "SELECT id FROM conversations WHERE external_id = ?1",
            [name],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    });
    w.db.writer()
        .execute(
            "INSERT INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) \
             VALUES (?1, 'conversation', ?2, 1, 'user', ?3)",
            params![f, conv_id, T0],
        )
        .unwrap();
}

/// Mid-month moments of January … August 2026, `n[i]` records in month i.
fn spread(n: &[usize]) -> Vec<i64> {
    let jan15 = 1_768_478_400_000; // 2026-01-15T12:00Z
    let mut out = Vec::new();
    for (m, k) in n.iter().enumerate() {
        let base =
            jan15 + i64::try_from(m).unwrap() * 30 * DAY + i64::try_from(m).unwrap() * DAY / 2;
        for j in 0..*k {
            out.push(base + i64::try_from(j).unwrap() * 60_000);
        }
    }
    out
}

#[test]
fn looking_back_finds_a_drift_a_break_and_a_comeback() {
    let w = world();
    topic(&w, "Family", &spread(&[8, 7, 6, 5, 4, 3, 2, 1]));
    topic(&w, "Loss", &spread(&[1, 2, 3, 4, 5, 6, 7, 8]));
    topic(&w, "Thesis", &spread(&[8, 8, 8, 8, 0, 0, 0, 0]));
    topic(&w, "Work", &spread(&[5, 5, 5, 5, 5, 5, 5, 5]));
    topic(&w, "Sailing", &spread(&[3, 0, 0, 0, 0, 3, 0, 0]));
    let r = w.db.reader().unwrap();
    // the numbers of the view against a reference query
    let counts = lookback::counts(&r).unwrap();
    let jan: i64 = r
        .query_row(
            "SELECT count(*) FROM records WHERE author = 'human' AND substr(local_day, 1, 7) = '2026-01'",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(counts["2026-01"].values().sum::<i64>(), jan);
    assert_eq!(counts["2026-01"]["Family"], 8);
    let lb = lookback::read(&r).unwrap();
    assert!(!lb.too_early);
    assert_eq!(lb.months.len(), 8);
    assert!(
        lb.drifts.iter().any(|d| d.topic.contains("Loss")),
        "{:?}",
        lb.drifts.iter().map(|d| &d.topic).collect::<Vec<_>>()
    );
    let brk = lb
        .breaks
        .iter()
        .find(|b| b.topic == "Thesis")
        .expect("thesis breaks");
    assert_eq!(brk.to, "2026-05");
    assert_eq!(brk.sentence, "Thesis stopped abruptly in May 2026.");
    assert_eq!(brk.quotes.len(), 2);
    let cb = lb
        .comebacks
        .iter()
        .find(|c| c.topic == "Sailing")
        .expect("sailing comes back");
    assert_eq!(cb.from, "2026-01");
    assert_eq!(cb.to, "2026-06");
    assert!(cb
        .sentence
        .starts_with("You came back to Sailing in June 2026"));
    assert!(lb.comebacks.iter().all(|c| c.topic != "Work"));
    for q in brk.quotes.iter().chain(&cb.quotes) {
        assert!(q.text.contains("thought number"));
    }
}

/// Critic 6A round 2: "Write down every glaze recipe with its firing." stood once with one date and
/// twice with another. A text is quoted once on the page, so it never carries two dates.
#[test]
fn looking_back_quotes_a_repeated_line_once_with_one_date() {
    let w = world();
    topic(&w, "Family", &spread(&[8, 7, 6, 5, 4, 3, 2, 1]));
    topic(&w, "Work", &spread(&[5, 5, 5, 5, 5, 5, 5, 5]));
    topic_said(
        &w,
        "Glaze",
        &spread(&[4, 0, 0, 0, 0, 4, 4, 4]),
        Some("Write down every glaze recipe with its firing."),
    );
    let lb = lookback::read(&w.db.reader().unwrap()).unwrap();
    let mut days: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for row in lb.comebacks.iter().chain(&lb.drifts).chain(&lb.breaks) {
        for q in &row.quotes {
            days.entry(q.text.clone()).or_default().push(q.day.clone());
        }
    }
    let glaze = days
        .get("Write down every glaze recipe with its firing.")
        .expect("the glaze line is quoted");
    assert_eq!(glaze.len(), 1, "{glaze:?}");
    for (t, d) in &days {
        assert_eq!(d.len(), 1, "{t} is quoted {} times: {d:?}", d.len());
    }
}

#[test]
fn looking_back_on_a_young_record_says_it_is_too_early() {
    let w = world();
    topic(&w, "Work", &spread(&[12]));
    let lb = lookback::read(&w.db.reader().unwrap()).unwrap();
    assert!(lb.too_early);
    assert!(lb.drifts.is_empty() && lb.breaks.is_empty());
}

// ------------------------------------------------------------------ energy

#[test]
fn energy_tiles_count_only_sourced_factors() {
    let w = world();
    let c = w.db.writer();
    let acc = |provider: &str, billing: &str| -> String {
        let id = new_id("acc");
        c.execute(
            "INSERT INTO ai_accounts(id, provider, billing, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, provider, billing, T0],
        )
        .unwrap();
        id
    };
    let google = acc("google", "metered");
    let anthropic = acc("anthropic", "metered");
    let ollama = acc("ollama", "free_local");
    let usage = |a: &str, model: &str, at: i64, ms: i64| {
        c.execute(
            "INSERT INTO ai_usage(account_id, step, model, tokens_in, tokens_out, cost_usd, at, duration_ms) \
             VALUES (?1, 'ask', ?2, 900, 100, 0.01, ?3, ?4)",
            params![a, model, at, ms],
        )
        .unwrap();
    };
    usage(&google, "gemini-2.5-pro", T0 - 1_000, 0);
    usage(&google, "gemini-2.5-pro", T0 - 2_000, 0);
    usage(&anthropic, "claude-opus-5-5", T0 - 3_000, 0);
    usage(&ollama, "qwen2.5:14b", T0 - 4_000, 60_000);
    usage(&google, "gemini-2.5-pro", T0 - 40 * DAY, 0); // last month
    let shipped = energy::factors(None);
    let day_start = T0 - 9 * 3_600_000;
    let month_start = T0 - 2 * DAY;
    // b5 (D-087): the shipped factors are not checked against their sources yet: no number, and
    // the tile says why
    let s = energy::tiles(&c, &shipped, day_start, month_start, T0).unwrap();
    assert_eq!(
        s["today"]["energy"]["status"],
        json!("no_reliable_estimate")
    );
    assert_eq!(s["today"]["energy"]["value"], serde_json::Value::Null);
    assert_eq!(
        s["today"]["energy"]["reason"],
        json!("factors not checked yet")
    );
    // once the owner has checked them (`checked: true` in the record's own copy), they count
    let mut f = shipped.clone();
    for c in f["classes"].as_object_mut().unwrap().values_mut() {
        for k in ["wh", "ml", "g_co2"] {
            if c[k]["checked"] == json!(false) {
                c[k]["checked"] = json!(true);
            }
        }
    }
    let t = energy::tiles(&c, &f, day_start, month_start, T0).unwrap();
    let e = &t["today"]["energy"];
    assert_eq!(e["status"], json!("estimate"));
    assert_eq!(e["label"], json!("≈ estimate"));
    assert!((e["value"].as_f64().unwrap() - 0.48).abs() < 1e-9);
    assert_eq!(e["covered"], json!(2));
    assert_eq!(
        e["uncovered"],
        json!(2),
        "Claude and the local model without watts"
    );
    assert!((t["today"]["water"]["value"].as_f64().unwrap() - 0.52).abs() < 1e-9);
    assert!((t["today"]["co2"]["value"].as_f64().unwrap() - 0.06).abs() < 1e-9);
    // the reference: Gemini requests of today × the sourced factor
    let n: i64 = c
        .query_row(
            "SELECT count(*) FROM ai_usage WHERE model LIKE 'gemini%' AND at >= ?1",
            [day_start],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 2);
    // the factors carry their sources; a class without one shows none
    let claude = t["factors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["class"] == "anthropic_claude")
        .unwrap();
    assert_eq!(claude["wh"]["value"], serde_json::Value::Null);
    // only uncovered use: no reliable estimate, never a number
    let none = energy::tiles(&c, &f, T0 - 3_500, month_start, T0 - 2_500).unwrap();
    assert_eq!(
        none["today"]["energy"]["status"],
        json!("no_reliable_estimate")
    );
    assert_eq!(none["today"]["energy"]["value"], serde_json::Value::Null);
    // a local model with a measured power draw: energy from runtime, no water
    let mut own = f.clone();
    own["classes"]["local"]["watts"] =
        json!({"value": 30.0, "source": "measured with powermetrics", "date": "2026-12-04"});
    let local = energy::tiles(&c, &own, T0 - 4_500, month_start, T0 - 3_500).unwrap();
    assert!((local["today"]["energy"]["value"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    assert_eq!(local["today"]["water"]["value"], json!(0.0));
    let _ = w.clock.now_ms();
}
