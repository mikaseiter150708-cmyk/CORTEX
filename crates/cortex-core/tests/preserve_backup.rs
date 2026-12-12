//! Phase 7: Preservation Package (17 C1, C4; tests 10, 11) and encrypted backup/restore (06 test 58).
//! The package is checked with its own Python checker, run as a separate program that knows
//! nothing of CORTEX (no import of this crate, standard library only).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::items_after_statements,
    clippy::uninlined_format_args,
    clippy::cast_possible_wrap,
    clippy::format_collect,
    reason = "tests"
)]

use cortex_core::backup::{self, Kdf};
use cortex_core::clock::{Clock, TestClock};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::preserve::{self, Format, Options};
use cortex_core::record::{self, NewRecord};
use cortex_core::Record;
use std::path::{Path, PathBuf};
use std::process::Command;

const T0: i64 = 1_796_115_600_000;

/// A record in a test home with two sealed days and one open day.
fn record(clock: &TestClock) -> (tempfile::TempDir, Record) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let rec = Record::open(Some(&home), &KeySource::File, clock).unwrap();
    for day in 0..3 {
        {
            let mut w = rec.db.writer();
            let tx = w
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            let l = Ledger::load(&tx, clock).unwrap();
            let src =
                record::ensure_source(&tx, "quick_capture", "Quick capture", None, T0).unwrap();
            for i in 0..7 {
                let text = format!(
                    "Day {day}, thought {i}: keep the ledger plain, \"quoted\", commas, and\nnew lines."
                );
                let r = NewRecord {
                    source_id: src.clone(),
                    source_kind: "quick_capture".into(),
                    dedupe_key: format!("d{day}k{i}"),
                    speaker: "user".into(),
                    author: "human".into(),
                    kind: Some("idea".into()),
                    text: text.clone(),
                    text_for_fp: text,
                    live: true,
                    meta: serde_json::json!({}),
                    ..NewRecord::default()
                };
                record::write_record(&tx, &l, &r).unwrap();
            }
            tx.commit().unwrap();
        }
        clock.advance(86_400_000);
        let w = rec.db.writer();
        Ledger::load(&w, clock).unwrap().seal_due(&w).unwrap();
    }
    (dir, rec)
}

/// A stand-in time-stamp token for the first sealed day: it names the stamped value, as a real
/// RFC 3161 reply does in its message imprint.
fn fake_stamp(rec: &Record) -> String {
    let w = rec.db.writer();
    let (day, fp): (String, Vec<u8>) = w
        .query_row(
            "SELECT day, fingerprint FROM blocks WHERE status <> 'open' ORDER BY day LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    use sha2::Digest;
    let digest = sha2::Sha256::digest(&fp);
    let mut token = b"0\x82fake-der-prefix".to_vec();
    token.extend_from_slice(&digest);
    token.extend_from_slice(b"fake-der-suffix");
    w.execute(
        "INSERT INTO block_timestamps(id, day, service, provider, status, token, requested_at)
         VALUES ('tsp_01JTESTSTAMP0000000000000', ?1, 'rfc3161', 'test-tsa', 'pending', ?2, ?3)",
        rusqlite::params![day, token, T0],
    )
    .unwrap();
    day
}

fn opts(format: Format, to: &Path) -> Options {
    Options {
        format,
        to: to.to_path_buf(),
        from_day: None,
        to_day: None,
        space: None,
        include_sqlite: false,
        now_ms: T0 + 3 * 86_400_000,
    }
}

fn python_check(target: &Path) -> (bool, String) {
    // the checker as a stranger runs it: from a folder of its own, isolated (-I), no CORTEX
    let checker = if target.is_dir() {
        target.join("data/verify/verify_archive.py")
    } else {
        let d = target.parent().unwrap().join("checker");
        std::fs::create_dir_all(&d).unwrap();
        let z = zip::ZipArchive::new(std::fs::File::open(target).unwrap()).unwrap();
        let name = z
            .file_names()
            .filter_map(Result::ok)
            .find(|n| n.ends_with("data/verify/verify_archive.py"))
            .unwrap()
            .to_string();
        let mut z = z;
        let mut f = z.by_name(&name).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut f, &mut s).unwrap();
        let p = d.join("verify_archive.py");
        std::fs::write(&p, s).unwrap();
        p
    };
    let out = Command::new("python3")
        .arg("-I")
        .arg(&checker)
        .arg(target)
        .current_dir(std::env::temp_dir())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn package(rec: &Record, to: &Path, include_sqlite: bool) -> PathBuf {
    let r = rec.db.reader().unwrap();
    let mut o = opts(Format::Preservation, to);
    o.include_sqlite = include_sqlite;
    let copy = |p: &Path| rec.db.export_plain(p);
    preserve::export(&r, &o, Some(&copy)).unwrap().path
}

#[test]
fn preservation_package_checks_without_cortex() {
    let clock = TestClock::new(T0, 1000);
    let (dir, rec) = record(&clock);
    let day = fake_stamp(&rec);
    let pkg = package(&rec, &dir.path().join("out"), false);
    for f in [
        "bagit.txt",
        "bag-info.txt",
        "manifest-sha256.txt",
        "tagmanifest-sha256.txt",
        "README.txt",
        "data/records/records.jsonl",
        "data/records/FIELDS.txt",
        "data/ledger/entries.jsonl",
        "data/ledger/blocks.jsonl",
        "data/ledger/timestamps.jsonl",
        "data/witnesses/witnesses.jsonl",
        "data/media/README.txt",
        "data/verify/verify_archive.py",
        "data/verify/cortex-verify/src/hash.rs",
        "data/verify/cortex-verify/reference/ref.py",
    ] {
        assert!(pkg.join(f).is_file(), "{f} missing");
    }
    // 17 test 10: the manifest holds for every payload file, and lists all of them
    let manifest = std::fs::read_to_string(pkg.join("manifest-sha256.txt")).unwrap();
    let mut listed = 0;
    for line in manifest.lines() {
        let (h, rel) = line.split_once("  ").unwrap();
        use sha2::Digest;
        let got = hex::encode(sha2::Sha256::digest(std::fs::read(pkg.join(rel)).unwrap()));
        assert_eq!(got, h, "{rel}");
        listed += 1;
    }
    let mut on_disk = 0;
    for e in walk(&pkg.join("data")) {
        on_disk += 1;
        assert!(
            manifest.contains(&format!("  data/{}", e)),
            "{e} not in the manifest"
        );
    }
    assert_eq!(listed, on_disk);
    // the README explains the check without software, in both languages
    let readme = std::fs::read_to_string(pkg.join("README.txt")).unwrap();
    assert!(readme.contains("shasum -a 256") && readme.contains("Prüfen"));
    assert!(readme.contains("cortex:entry:v2"));
    // hash_alg is in every exported entry (17 C4)
    let entries = std::fs::read_to_string(pkg.join("data/ledger/entries.jsonl")).unwrap();
    assert!(entries
        .lines()
        .all(|l| l.contains("\"hash_alg\":\"sha256\"")));
    assert_eq!(
        entries.lines().count() as i64,
        rec.db
            .reader()
            .unwrap()
            .query_row("SELECT count(*) FROM ledger_entries", [], |r| r
                .get::<_, i64>(0))
            .unwrap()
    );
    // 17 test 11: the plain-Python checker confirms the chain, all blocks and the stamp binding
    let (ok, out) = python_check(&pkg);
    assert!(ok, "{out}");
    assert!(out.contains("VALID"), "{out}");
    assert!(out.contains("3 sealed day blocks"), "{out}");
    assert!(out.contains("1 time stamp files"), "{out}");
    assert!(out.contains("21 records equal their sealed text"), "{out}");
    assert!(!out.contains("FAIL"), "{out}");
    let _ = day;
}

fn walk(dir: &Path) -> Vec<String> {
    fn go(root: &Path, d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                go(root, &p, out);
            } else {
                out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    let mut v = Vec::new();
    go(dir, dir, &mut v);
    v
}

#[test]
fn preservation_package_detects_changes() {
    let clock = TestClock::new(T0, 1000);
    let (dir, rec) = record(&clock);
    // a changed record text: the manifest and the sealed text both catch it
    let pkg = package(&rec, &dir.path().join("a"), false);
    let p = pkg.join("data/records/records.jsonl");
    let s = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, s.replacen("thought 3", "thought 9", 1)).unwrap();
    let (ok, out) = python_check(&pkg);
    assert!(!ok, "{out}");
    assert!(
        out.contains("FAIL    B2") && out.contains("FAIL    R1"),
        "{out}"
    );
    // a changed ledger entry with a re-made manifest: the chain still catches it
    let pkg = package(&rec, &dir.path().join("b"), false);
    let p = pkg.join("data/ledger/entries.jsonl");
    let s = std::fs::read_to_string(&p).unwrap();
    let mut lines: Vec<String> = s.lines().map(String::from).collect();
    let mut e: serde_json::Value = serde_json::from_str(&lines[3]).unwrap();
    e["sealed_at_us"] = serde_json::json!(e["sealed_at_us"].as_i64().unwrap() - 1_000_000);
    lines[3] = e.to_string();
    std::fs::write(&p, lines.join("\n") + "\n").unwrap();
    remake_manifest(&pkg);
    let (ok, out) = python_check(&pkg);
    assert!(!ok, "{out}");
    assert!(out.contains("FAIL    L3"), "{out}");
    assert!(!out.contains("FAIL    B2"), "{out}");
}

fn remake_manifest(pkg: &Path) {
    use sha2::Digest;
    let mut files = walk(&pkg.join("data"));
    files.sort();
    let m: String = files
        .iter()
        .map(|f| {
            format!(
                "{}  data/{f}\n",
                hex::encode(sha2::Sha256::digest(
                    std::fs::read(pkg.join("data").join(f)).unwrap()
                ))
            )
        })
        .collect();
    std::fs::write(pkg.join("manifest-sha256.txt"), m).unwrap();
    let tags: String = [
        "README.txt",
        "bag-info.txt",
        "bagit.txt",
        "manifest-sha256.txt",
    ]
    .iter()
    .map(|f| {
        format!(
            "{}  {f}\n",
            hex::encode(sha2::Sha256::digest(std::fs::read(pkg.join(f)).unwrap()))
        )
    })
    .collect();
    std::fs::write(pkg.join("tagmanifest-sha256.txt"), tags).unwrap();
}

#[test]
fn zip_json_csv_markdown_and_plain_sqlite() {
    let clock = TestClock::new(T0, 1000);
    let (dir, rec) = record(&clock);
    let out = dir.path().join("out");
    let r = rec.db.reader().unwrap();
    // zip: the same package, checked inside the zip
    let z = preserve::export(&r, &opts(Format::Zip, &out), None).unwrap();
    assert_eq!(z.format, "zip");
    assert!(z.path.extension().is_some_and(|e| e == "zip"));
    let (ok, text) = python_check(&z.path);
    assert!(ok, "{text}");
    assert!(!out
        .read_dir()
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().ends_with(".partial")));
    // json
    let j = preserve::export(&r, &opts(Format::Json, &out), None).unwrap();
    assert_eq!(j.records, 21);
    let lines = std::fs::read_to_string(j.path.join("records.jsonl")).unwrap();
    assert_eq!(lines.lines().count(), 21);
    for l in lines.lines() {
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        assert!(v["text"]
            .as_str()
            .unwrap()
            .contains("keep the ledger plain"));
    }
    // csv: a header plus one row per record; quoted fields keep commas and new lines
    let c = preserve::export(&r, &opts(Format::Csv, &out), None).unwrap();
    let text = std::fs::read_to_string(&c.path).unwrap();
    assert!(text.starts_with("id,created_at,local_day,"));
    assert_eq!(text.matches("\r\n").count(), 22);
    assert!(text.contains(
        "\"Day 0, thought 0: keep the ledger plain, \"\"quoted\"\", commas, and\nnew lines.\""
    ));
    // markdown: one file per day
    let m = preserve::export(&r, &opts(Format::Markdown, &out), None).unwrap();
    assert_eq!(std::fs::read_dir(m.path.join("days")).unwrap().count(), 3);
    // a filter by day narrows the records, never the ledger
    let mut o = opts(Format::Json, &out);
    let first_day: String = r
        .query_row("SELECT min(local_day) FROM records", [], |x| x.get(0))
        .unwrap();
    o.to_day = Some(first_day);
    assert_eq!(preserve::export(&r, &o, None).unwrap().records, 7);
    drop(r);
    // the plain SQLite copy opens without a key
    let pkg = package(&rec, &dir.path().join("plain"), true);
    let plain = rusqlite::Connection::open(pkg.join("data/sqlite/cortex.sqlite")).unwrap();
    let n: i64 = plain
        .query_row("SELECT count(*) FROM records", [], |x| x.get(0))
        .unwrap();
    assert_eq!(n, 21);
    let (ok, text) = python_check(&pkg);
    assert!(ok, "{text}");
    // an export never overwrites
    let again =
        preserve::export(&rec.db.reader().unwrap(), &opts(Format::Csv, &out), None).unwrap();
    assert_ne!(again.path, c.path);
}

#[test]
fn backup_restores_on_a_fresh_folder_and_refuses_wrong_or_changed() {
    let clock = TestClock::new(T0, 1000);
    let (dir, rec) = record(&clock);
    std::fs::create_dir_all(rec.home.root().join("vault/Cortex")).unwrap();
    std::fs::write(rec.home.root().join("vault/Cortex/idea.md"), "# idea\n").unwrap();
    let to = dir.path().join("backups");
    let pass = b"correct horse battery staple";
    let w = backup::write(
        &rec.db,
        &rec.home,
        &to,
        pass,
        Kdf::for_tests(),
        clock.now_ms(),
    )
    .unwrap();
    assert_eq!(w.files, 2);
    assert!(w.path.to_string_lossy().ends_with(".cortexbackup"));
    let bytes = std::fs::read(&w.path).unwrap();
    // no plain text of the record in the file (17 test 12, 06 A16)
    let hay = String::from_utf8_lossy(&bytes);
    assert!(!hay.contains("keep the ledger plain") && !hay.contains("SQLite format"));
    assert!(!hay.contains("# idea"));
    // the manifest can be read with the passphrase, never shows the key
    let m = backup::inspect(&w.path, pass).unwrap();
    assert_eq!(m["ledger_head"]["seq"], w.head_seq);
    assert!(m.get("db_key").is_none());
    // wrong passphrase
    let fresh = dir.path().join("fresh");
    let e = backup::restore(&w.path, b"wrong horse", &fresh, &KeySource::File, &clock).unwrap_err();
    assert!(e.to_string().contains("wrong passphrase"), "{e}");
    assert!(!fresh.join("cortex.db").exists());
    // one changed byte, or a cut file
    for (name, f) in [
        ("changed", {
            let mut b = bytes.clone();
            let i = b.len() / 2;
            b[i] ^= 1;
            b
        }),
        ("cut", bytes[..bytes.len() - 20].to_vec()),
        ("cut-at-chunk", bytes[..53 + 65_536 + 16].to_vec()),
    ] {
        let p = dir.path().join(format!("{name}.cortexbackup"));
        std::fs::write(&p, f).unwrap();
        let target = dir.path().join(format!("t-{name}"));
        assert!(
            backup::restore(&p, pass, &target, &KeySource::File, &clock).is_err(),
            "{name}"
        );
        assert!(!target.join("cortex.db").exists(), "{name}");
    }
    // the right one, on a fresh folder
    let before: i64 = rec
        .db
        .reader()
        .unwrap()
        .query_row("SELECT count(*) FROM records", [], |r| r.get(0))
        .unwrap();
    let r = backup::restore(&w.path, pass, &fresh, &KeySource::File, &clock).unwrap();
    assert_eq!(r.backup_head_seq, w.head_seq);
    assert_eq!(r.verify, "ok");
    assert_eq!(r.restored_seq, u64::try_from(w.head_seq).unwrap() + 1);
    // a new master key: the old key file does not open the restored record
    let old_key = std::fs::read_to_string(rec.home.root().join("dev.key")).unwrap();
    let new_key = std::fs::read_to_string(fresh.join("dev.key")).unwrap();
    assert_ne!(old_key, new_key);
    assert_eq!(
        std::fs::read_to_string(fresh.join("vault/Cortex/idea.md")).unwrap(),
        "# idea\n"
    );
    drop(rec);
    let again = Record::open(Some(&fresh), &KeySource::File, &clock).unwrap();
    let rd = again.db.reader().unwrap();
    let after: i64 = rd
        .query_row("SELECT count(*) FROM records", [], |r| r.get(0))
        .unwrap();
    assert_eq!(after, before);
    let reason: String = rd
        .query_row(
            "SELECT p.envelope FROM ledger_entries e JOIN ledger_payloads p ON p.seq = e.seq WHERE e.seq = ?1",
            [i64::try_from(r.restored_seq).unwrap()],
            |x| x.get::<_, Vec<u8>>(0),
        )
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap();
    assert!(reason.contains("restored_from_backup"));
    assert!(reason.contains(&format!("backup_head_seq={}", w.head_seq)));
    drop(rd);
    let w2 = again.db.writer();
    let l = Ledger::load(&w2, &clock).unwrap();
    let v = cortex_core::verify::verify(&w2, &l, true).unwrap();
    assert_eq!(v.result(), "ok");
    drop(w2);
    // a folder that already holds a record is never overwritten
    let e = backup::restore(&w.path, pass, &fresh, &KeySource::File, &clock).unwrap_err();
    assert!(e.to_string().contains("already holds a record"), "{e}");
    // a backup inside the record folder is refused
    assert!(backup::write(
        &again.db,
        &again.home,
        &fresh.join("inside"),
        pass,
        Kdf::for_tests(),
        clock.now_ms()
    )
    .is_err());
    // an empty passphrase protects nothing
    assert!(backup::write(
        &again.db,
        &again.home,
        &to,
        b"  ",
        Kdf::for_tests(),
        clock.now_ms()
    )
    .is_err());
}
