//! Phase 6, items 19–20: activity sources I (17 A; tests 1, 2, 4, 16) and the cross-check (17 B;
//! tests 3–8, 19). Git runs on invented repositories under the build's temporary folder, mails are
//! invented and signed with a key made in the test; nothing touches a real home or the network.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::case_sensitive_file_extension_comparisons,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::activity::{self, day, git, mail};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::record::ensure_source;
use cortex_core::witness;
use cortex_verify::witness::{dkim, ed25519, sshsig};
use lessons_common::*;
use rusqlite::params;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("p6b-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap()
}

fn sh(repo: &Path, args: &[&str], email: &str, at: i64) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("HOME", repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Lena")
        .env("GIT_AUTHOR_EMAIL", email)
        .env("GIT_COMMITTER_NAME", "Lena")
        .env("GIT_COMMITTER_EMAIL", email)
        .env("GIT_AUTHOR_DATE", format!("@{} +0100", at / 1000))
        .env("GIT_COMMITTER_DATE", format!("@{} +0100", at / 1000))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

const SEED: [u8; 32] = [9u8; 32];

/// A repository with four commits: two own, one by someone else, one own written with an agent,
/// the last one signed with an SSH key.
fn repo(dir: &Path) -> PathBuf {
    let r = dir.join("app");
    std::fs::create_dir_all(&r).unwrap();
    sh(&r, &["init", "-q", "-b", "main"], "lena@test.example", T0);
    std::fs::write(r.join("a.txt"), "one\n").unwrap();
    sh(&r, &["add", "."], "lena@test.example", T0);
    sh(
        &r,
        &["commit", "-q", "-m", "Start the app"],
        "lena@test.example",
        T0,
    );
    std::fs::write(r.join("b.txt"), "two\nthree\n").unwrap();
    sh(&r, &["add", "."], "ann@other.example", T0 + HOUR);
    sh(
        &r,
        &["commit", "-q", "-m", "Ann's change"],
        "ann@other.example",
        T0 + HOUR,
    );
    std::fs::write(r.join("a.txt"), "one\nfour\n").unwrap();
    sh(&r, &["add", "."], "lena@test.example", T0 + 2 * HOUR);
    sh(
        &r,
        &[
            "commit",
            "-q",
            "-m",
            "Fix start\n\nCo-Authored-By: Claude <noreply@anthropic.com>",
        ],
        "lena@test.example",
        T0 + 2 * HOUR,
    );
    std::fs::write(r.join("c.txt"), "five\n").unwrap();
    sh(&r, &["add", "."], "lena@test.example", T0 + 3 * HOUR);
    sh(
        &r,
        &["commit", "-q", "-m", "Signed release"],
        "lena@test.example",
        T0 + 3 * HOUR,
    );
    // sign the last commit with an SSH key: the same object with a gpgsig header
    let head = sh(&r, &["rev-parse", "HEAD"], "lena@test.example", T0);
    let obj = sh(&r, &["cat-file", "commit", &head], "lena@test.example", T0) + "\n";
    let sig = sshsig::sign(&SEED, obj.as_bytes(), "git").unwrap();
    let (hdr, body) = obj.split_once("\n\n").unwrap();
    let gpgsig = format!(
        "gpgsig {}",
        sig.trim_end().lines().collect::<Vec<_>>().join("\n ")
    );
    let signed = format!("{hdr}\n{gpgsig}\n\n{body}");
    let f = dir.join("signed.obj");
    std::fs::write(&f, signed).unwrap();
    let new = sh(
        &r,
        &["hash-object", "-t", "commit", "-w", f.to_str().unwrap()],
        "lena@test.example",
        T0,
    );
    sh(
        &r,
        &["update-ref", "refs/heads/main", &new],
        "lena@test.example",
        T0,
    );
    r
}

#[test]
fn sources_are_off_switching_writes_the_ledger_and_pause_is_a_gap() {
    let env = bare();
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    for k in activity::KINDS {
        assert!(!activity::enabled(&w, k).unwrap(), "{k} is off by default");
    }
    let on = activity::set_enabled(&w, &l, "git", true).unwrap();
    let op: String = w
        .query_row(
            "SELECT op FROM ledger_entries WHERE seq = ?1",
            [on["seq"].as_i64().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(op, "add");
    env.clock.advance(90_000);
    let off = activity::set_enabled(&w, &l, "git", false).unwrap();
    let op: String = w
        .query_row(
            "SELECT op FROM ledger_entries WHERE seq = ?1",
            [off["seq"].as_i64().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(op, "add");
    assert_eq!(
        w.query_row(
            "SELECT count(*) FROM ledger_payloads WHERE seq = ?1 AND instr(CAST(envelope AS TEXT), 'capture_paused') > 0",
            [off["seq"].as_i64().unwrap()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    env.clock.advance(60_000);
    let back = activity::set_enabled(&w, &l, "git", true).unwrap();
    assert!(back["gap_seconds"].as_i64().unwrap() >= 60);
    let open: i64 = w
        .query_row(
            "SELECT count(*) FROM activity_gaps WHERE ended_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open, 0);
    activity::set_retention(&w, "git", Some(30), false).unwrap();
    assert!(activity::set_retention(&w, "git", Some(0), false).is_err());
    let list = activity::list(&w).unwrap();
    let g = list.iter().find(|s| s["source"] == "git").unwrap();
    assert_eq!(
        (g["enabled"].as_bool(), g["retention_days"].as_i64()),
        (Some(true), Some(30))
    );
}

#[test]
fn git_own_commits_agents_and_signatures() {
    let env = bare();
    // the commits are dated T0..T0+3h; the import runs a day later
    env.clock.set(T0 + DAY);
    let dir = tmp();
    let r = repo(dir.path());
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    let own = vec!["lena@test.example".to_string()];
    let keys = vec![sshsig::public_line(&SEED).unwrap()];
    assert!(
        git::import(&w, &l, &r, &own, &keys).is_err(),
        "off by default"
    );
    activity::set_enabled(&w, &l, "git", true).unwrap();
    let s = git::import(&w, &l, &r, &own, &keys).unwrap();
    assert_eq!((s.commits, s.own, s.new), (4, 3, 3));
    assert_eq!((s.signed, s.witnesses), (1, 1));
    drop(w);
    let rows = env.rows(
        "SELECT r.speaker, r.author, substr(r.text, 1, 14), r.claimed_at FROM records r JOIN sources s ON s.id = r.source_id
          WHERE s.kind = 'git' ORDER BY r.claimed_at",
    );
    assert_eq!(rows[0][0], "user");
    assert_eq!(rows[0][1], "human");
    assert_eq!(rows[0][2], "Start the app\n");
    assert_eq!(rows[0][3], T0 / 1000 * 1000);
    assert_eq!(
        (rows[1][0].as_str(), rows[1][1].as_str()),
        (Some("machine"), Some("machine"))
    );
    assert!(env
        .text("SELECT text FROM records WHERE text LIKE 'Fix start%'", &[])
        .contains("1 files changed, +1 −0"));
    // test 4: the signed commit has a valid witness with the own key, the unsigned ones none
    let wit =
        env.rows("SELECT kind, valid, json_extract(details_json, '$.own_key') FROM witnesses");
    assert_eq!(wit, vec![json!(["git_signature", 1, 1])]);
    let seq: i64 = env.num(
        "SELECT r.ledger_seq FROM records r WHERE r.text LIKE 'Signed release%'",
        &[],
    );
    assert_eq!(env.num("SELECT ledger_seq FROM witnesses", &[]), seq);
    // a second import adds nothing
    let w = env.db.writer();
    let s = git::import(&w, &l, &r, &own, &keys).unwrap();
    assert_eq!((s.new, s.witnesses), (0, 0));
}

fn write_mbox(dir: &Path, signed_sent: &[u8]) -> PathBuf {
    let mut m = b"From lena@test.example Tue Dec  1 10:00:00 2026\n".to_vec();
    m.extend_from_slice(
        &String::from_utf8_lossy(signed_sent)
            .replace("\r\n", "\n")
            .into_bytes(),
    );
    m.extend_from_slice(b"\nFrom ann@other.example Tue Dec  1 11:00:00 2026\nFrom: Ann K <ann@other.example>\nTo: lena@test.example\nSubject: Re: Print run\nDate: Tue, 1 Dec 2026 11:00:00 +0100\nMessage-ID: <reply-1@other.example>\n\nThanks, 4000 is fine. Private: my number is 079.\n");
    let p = dir.join("Sent.mbox");
    std::fs::write(&p, m).unwrap();
    p
}

fn sent_mail(der: &[u8]) -> Vec<u8> {
    dkim::sign(
        b"From: Lena <lena@test.example>\r\nTo: ann@other.example\r\nSubject: Print run\r\nDate: Tue, 1 Dec 2026 10:00:00 +0100\r\nMessage-ID: <sent-1@test.example>\r\n\r\nHello Ann, the run is 4000 copies.\r\n",
        "test.example",
        "sel1",
        &["from", "to", "subject", "date", "message-id"],
        der,
    )
    .unwrap()
}

#[test]
fn mail_sent_human_received_quoted_and_dkim() {
    let env = bare();
    let dir = tmp();
    let (der, txt) = dkim::test_keys(1024).unwrap();
    let raw = sent_mail(&der);
    let mbox = write_mbox(dir.path(), &raw);
    let archive = dir.path().join("witness");
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    let own = vec!["lena@test.example".to_string()];
    let opt = mail::MailImport {
        mailbox: dir.path(),
        files: std::slice::from_ref(&mbox),
        own: &own,
        received_body: false,
        archive: Some(&archive),
    };
    assert!(mail::import(&w, &l, &opt).is_err(), "off by default");
    activity::set_enabled(&w, &l, "email", true).unwrap();
    mail::archive_key(&w, "test.example", "sel1", &txt, T0).unwrap();
    let s = mail::import(&w, &l, &opt).unwrap();
    assert_eq!(
        (s.messages, s.sent, s.received, s.new, s.dkim),
        (2, 1, 1, 2, 1)
    );
    drop(w);
    // test 2
    let rows = env.rows(
        "SELECT r.speaker, r.author, r.text FROM records r JOIN sources s ON s.id = r.source_id WHERE s.kind = 'email' ORDER BY r.claimed_at",
    );
    assert_eq!(
        (rows[0][0].as_str(), rows[0][1].as_str()),
        (Some("user"), Some("human"))
    );
    assert!(rows[0][2]
        .as_str()
        .unwrap()
        .contains("the run is 4000 copies"));
    assert_eq!(
        (rows[1][0].as_str(), rows[1][1].as_str()),
        (Some("other"), Some("quoted"))
    );
    let received = rows[1][2].as_str().unwrap();
    assert_eq!(
        received,
        "Subject: Re: Print run\nFrom: Ann K <ann@other.example>"
    );
    assert!(
        !received.contains("079"),
        "no received body without the switch"
    );
    assert_eq!(
        env.num("SELECT count(*) FROM conversations c JOIN sources s ON s.id = c.source_id WHERE s.kind = 'email'", &[]),
        1,
        "one thread"
    );
    // test 3: the archived bytes check out; one changed character does not
    let (ev, valid): (String, i64) = {
        let r = env.rows("SELECT evidence_ref, valid FROM witnesses WHERE kind = 'dkim'");
        (r[0][0].as_str().unwrap().into(), r[0][1].as_i64().unwrap())
    };
    assert_eq!(valid, 1);
    let bytes = std::fs::read(&ev).unwrap();
    let w = env.db.writer();
    assert_eq!(mail::check_raw(&w, &bytes).unwrap().0, Some(1));
    let bad = String::from_utf8(bytes)
        .unwrap()
        .replace("4000 copies", "4001 copies");
    assert_eq!(mail::check_raw(&w, bad.as_bytes()).unwrap().0, Some(0));
    // with the switch on, a new received mail keeps its body
    let p2 = dir.path().join("in.eml");
    std::fs::write(&p2, b"From: Bob <bob@x.example>\nSubject: Hi\nDate: Wed, 2 Dec 2026 09:00:00 +0100\nMessage-ID: <b1@x>\n\nThe body stays.\n").unwrap();
    let opt = mail::MailImport {
        mailbox: dir.path(),
        files: std::slice::from_ref(&p2),
        own: &own,
        received_body: true,
        archive: None,
    };
    mail::import(&w, &l, &opt).unwrap();
    drop(w);
    assert!(env
        .text(
            "SELECT text FROM records WHERE text LIKE 'Subject: Hi%'",
            &[]
        )
        .ends_with("The body stays."));
}

#[test]
fn corroboration_ladder_cosign_clock_and_licence_minimum() {
    let env = bare();
    let dir = tmp();
    let (der, txt) = dkim::test_keys(1024).unwrap();
    let mbox = write_mbox(dir.path(), &sent_mail(&der));
    let own = vec!["lena@test.example".to_string()];
    {
        let w = env.db.writer();
        let l = Ledger::load(&w, &env.clock).unwrap();
        activity::set_enabled(&w, &l, "email", true).unwrap();
        let opt = mail::MailImport {
            mailbox: dir.path(),
            files: std::slice::from_ref(&mbox),
            own: &own,
            received_body: false,
            archive: None,
        };
        mail::import(&w, &l, &opt).unwrap();
    }
    let sent = env.text("SELECT id FROM records WHERE speaker = 'user'", &[]);
    let received = env.text("SELECT id FROM records WHERE speaker = 'other'", &[]);
    let seq = env.num("SELECT ledger_seq FROM records WHERE id = ?1", &[&sent]);
    let w = env.db.writer();
    // the day is still open: only local
    assert_eq!(witness::score(&w, seq).unwrap().0, 0);
    // sealed: 1
    env.clock.advance(3 * DAY);
    let l = Ledger::load(&w, &env.clock).unwrap();
    l.seal_due(&w).unwrap();
    assert_eq!(witness::score(&w, seq).unwrap().0, 1);
    // stamped: 2
    let (day, _) = witness::block_state(&w, seq).unwrap().unwrap();
    w.execute(
        "UPDATE blocks SET status = 'stamped', timestamp_token = x'00', timestamp_service = 'rfc3161', timestamped_at = ?2 WHERE day = ?1",
        params![day, env.now()],
    )
    .unwrap();
    assert_eq!(witness::score(&w, seq).unwrap().0, 2);
    // + DKIM: 3 (the key archived later, the check run again)
    mail::archive_key(&w, "test.example", "sel1", &txt, T0).unwrap();
    let raw = sent_mail(&der);
    let (valid, details) = mail::check_raw(&w, &raw).unwrap();
    witness::add(&w, seq, "dkim", "sha256:x", valid, &details, env.now()).unwrap();
    assert_eq!(witness::score(&w, seq).unwrap().0, 3);
    // + a signed commit: 4
    witness::add(
        &w,
        seq,
        "git_signature",
        "git:repo#abc",
        Some(1),
        &json!({}),
        env.now(),
    )
    .unwrap();
    assert_eq!(witness::score(&w, seq).unwrap().0, 4);
    // test 6: a co-signature checked against the person's registered key; a wrong key does not count
    let seed = [3u8; 32];
    let pk = hex::encode(ed25519::public_key(&seed).unwrap());
    let anna = witness::add_person(&w, "Anna", &pk, "qr_meeting", T0).unwrap();
    let hash: Vec<u8> = w
        .query_row(
            "SELECT entry_hash FROM ledger_entries WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .unwrap();
    let forged = hex::encode(ed25519::sign(&[4u8; 32], &hash).unwrap());
    assert!(!witness::cosign(&w, seq, &anna, &forged, env.now()).unwrap());
    assert_eq!(witness::score(&w, seq).unwrap().0, 4);
    let good = hex::encode(ed25519::sign(&seed, &hash).unwrap());
    assert!(witness::cosign(&w, seq, &anna, &good, env.now()).unwrap());
    // test 7: … + witness: 5
    let (s, list) = witness::score(&w, seq).unwrap();
    assert_eq!(s, 5);
    assert_eq!(list[0]["kind"], "public_timestamp");
    assert_eq!(witness::compute(&w, seq, env.now()).unwrap(), 5);
    // test 19: a minimum of 2 keeps the stamped entry, not one whose day is only sealed
    let rseq: i64 = w
        .query_row(
            "SELECT ledger_seq FROM records WHERE id = ?1",
            [&received],
            |r| r.get(0),
        )
        .unwrap();
    assert!(witness::score(&w, rseq).unwrap().0 >= 2, "same day block");
    let kept = witness::at_least(&w, &[sent.clone(), received.clone()], 3).unwrap();
    assert_eq!(kept, vec![sent.clone()]);
    // test 8: the clock ten minutes ahead of the reference → one warning in the ledger
    let now = env.now();
    w.execute(
        "INSERT INTO clock_checks(local_ms, reference_ms, source) VALUES (?1, ?2, 'rfc3161:test'), (?1, ?1, 'ntp:test')",
        params![now, now - 10 * 60_000],
    )
    .unwrap();
    let l = Ledger::load(&w, &env.clock).unwrap();
    let report = witness::nightly(&w, &l).unwrap();
    assert_eq!(report["clock_warnings"].as_array().unwrap().len(), 1);
    assert_eq!(report["clock_warnings"][0]["drift_seconds"], 600);
    let n: i64 = w
        .query_row(
            "SELECT count(*) FROM ledger_payloads p WHERE instr(CAST(p.envelope AS TEXT), 'clock_drift_warning') > 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
    // once only
    let again = witness::nightly(&w, &l).unwrap();
    assert_eq!(again["clock_warnings"].as_array().unwrap().len(), 0);
    // the proof package part
    let files = witness::bundle(&w, &[seq]).unwrap();
    assert_eq!(files[0].0, "witnesses/witnesses.json");
    let v: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
    assert_eq!(v["entries"][0]["score"], 5);
}

fn store(env: &Env, kind: &str, label: &str, text: &str) {
    let w = env.db.writer();
    let source = ensure_source(&w, kind, label, Some(&format!("/test/{kind}")), T0).unwrap();
    let tx = w.unchecked_transaction().unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let conv = NormConversation {
        external_id: "chat-1".into(),
        title: Some("chat".into()),
        ..NormConversation::default()
    };
    let msg = NormMessage {
        external_id: "msg-1".into(),
        speaker: "user".into(),
        author: "human".into(),
        claimed_at_ms: Some(T0),
        text: text.into(),
        ..NormMessage::default()
    };
    let capture = if kind.starts_with("browser") {
        Capture::Live
    } else {
        Capture::Import
    };
    store_batch(&tx, &l, &source, kind, "anthropic", &conv, &[msg], capture).unwrap();
    tx.commit().unwrap();
}

#[test]
fn export_against_live_capture_and_the_day_view() {
    let env = bare();
    store(
        &env,
        "browser_ext_claude",
        "Browser: Claude",
        "the plan has three steps and a budget",
    );
    env.clock.advance(HOUR);
    store(
        &env,
        "claude_export",
        "Claude export",
        "the plan has four steps and a budget",
    );
    let w = env.db.writer();
    let (written, diffs) = witness::collect(&w, env.now()).unwrap();
    assert_eq!((written, diffs), (1, 1));
    let inbox: i64 = w
        .query_row(
            "SELECT count(*) FROM inbox_items WHERE kind = 'export_differs'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(inbox, 1);
    let valid: i64 = w
        .query_row(
            "SELECT valid FROM witnesses WHERE kind = 'provider_export'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(valid, 0);
    drop(w);
    // test 16: the Day view, every on source on one clock
    let d = env.text("SELECT local_day FROM records LIMIT 1", &[]);
    let v = day::day(&env.db.reader().unwrap(), &d).unwrap();
    // the export is the current version of the message; the live one stays in the record
    assert_eq!(v["counts"]["chats"], 1);
    assert_eq!(v["tracks"][0]["track"], "chats");
}

/// Runs the package's own `verify.py` the way a stranger would: a fresh folder, plain `python3 -I`,
/// an empty environment. Returns (exit code, output). `None` without a Python 3 on this machine.
fn stranger_verify_py(dir: &Path, target: &str) -> Option<(i32, String)> {
    let out = Command::new("python3")
        .arg("-I")
        .arg("verify.py")
        .arg(target)
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .ok()?;
    Some((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    ))
}

/// 17 test 9: a proof package with witnesses is checkable without CORTEX (the plain-Python
/// checker, standard library only), and so is it with `cortex-verify`. The DKIM-signed mail and a
/// trusted person's co-signature are checked again from the package; a forged co-signature that
/// CORTEX recorded as not valid stays listed and does not count; a signed commit is listed as not
/// re-checkable (the repository is not in the package). A changed mail with its hash in proof.json
/// adjusted (so the file list still holds) makes both checkers say the package does not hold.
#[test]
fn spec17_t09_proof_package_with_witnesses_checks_without_cortex() {
    use cortex_core::proof_export::{export, Variant};
    let env = bare();
    let dir = tmp();
    let (der, txt) = dkim::test_keys(1024).unwrap();
    let mbox = write_mbox(dir.path(), &sent_mail(&der));
    let archive = dir.path().join("witness");
    let own = vec!["lena@test.example".to_string()];
    {
        let w = env.db.writer();
        let l = Ledger::load(&w, &env.clock).unwrap();
        activity::set_enabled(&w, &l, "email", true).unwrap();
        mail::archive_key(&w, "test.example", "sel1", &txt, T0).unwrap();
        let opt = mail::MailImport {
            mailbox: dir.path(),
            files: std::slice::from_ref(&mbox),
            own: &own,
            received_body: false,
            archive: Some(&archive),
        };
        assert_eq!(mail::import(&w, &l, &opt).unwrap().dkim, 1);
    }
    let sent = env.text("SELECT id FROM records WHERE speaker = 'user'", &[]);
    let seq = env.num("SELECT ledger_seq FROM records WHERE id = ?1", &[&sent]);
    let w = env.db.writer();
    env.clock.advance(3 * DAY);
    Ledger::load(&w, &env.clock).unwrap().seal_due(&w).unwrap();
    let hash: Vec<u8> = w
        .query_row(
            "SELECT entry_hash FROM ledger_entries WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .unwrap();
    let seed = [3u8; 32];
    let pk = hex::encode(ed25519::public_key(&seed).unwrap());
    let anna = witness::add_person(&w, "Anna", &pk, "qr_meeting", T0).unwrap();
    let forged = hex::encode(ed25519::sign(&[4u8; 32], &hash).unwrap());
    assert!(!witness::cosign(&w, seq, &anna, &forged, env.now()).unwrap());
    let good = hex::encode(ed25519::sign(&seed, &hash).unwrap());
    assert!(witness::cosign(&w, seq, &anna, &good, env.now()).unwrap());
    witness::add(
        &w,
        seq,
        "git_signature",
        "git:/Users/someone/private-repo#abc123",
        Some(1),
        &json!({"format": "ssh", "commit": "abc123"}),
        env.now(),
    )
    .unwrap();
    let seq_u = u64::try_from(seq).unwrap();
    let proof = export(&w, seq_u, Variant::Reveal, T0).unwrap();
    // the package carries the witnesses, not the local paths behind them
    let names: Vec<String> = {
        let z = zip::ZipArchive::new(std::io::Cursor::new(&proof.bytes)).unwrap();
        z.file_names().map(|n| n.unwrap().into_owned()).collect()
    };
    assert!(
        names.iter().any(|n| n == "witnesses/witnesses.json"),
        "{names:?}"
    );
    let eml = names
        .iter()
        .find(|n| n.starts_with("witnesses/") && n.ends_with(".eml"))
        .expect("the signed mail is in the package")
        .clone();
    let text = String::from_utf8_lossy(&proof.bytes).into_owned();
    assert!(!text.contains("private-repo") && !text.contains(&*archive.to_string_lossy()));

    // a stranger's folder: only the zip and the verify.py taken out of it
    let stranger = dir.path().join("stranger");
    std::fs::create_dir_all(&stranger).unwrap();
    std::fs::write(stranger.join("proof.zip"), &proof.bytes).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&proof.bytes)).unwrap();
    let mut py = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name("verify.py").unwrap(), &mut py).unwrap();
    std::fs::write(stranger.join("verify.py"), &py).unwrap();
    let Some((code, out)) = stranger_verify_py(&stranger, "proof.zip") else {
        eprintln!("no python3 here: the plain-Python half of 17 test 9 was not run");
        return;
    };
    println!("--- verify.py on the package (stranger's folder)\n{out}");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("CONSISTENT"), "{out}");
    assert!(
        out.contains("OK      W1  DKIM signature of test.example: valid"),
        "{out}"
    );
    assert!(
        out.contains("OK      W1  co-signature of Anna: valid"),
        "{out}"
    );
    assert!(
        out.contains("SKIP    W1  co-signature of Anna: recorded as not valid"),
        "{out}"
    );
    assert!(out.contains("SKIP    W1  git signature: listed"), "{out}");

    // the same package with cortex-verify (Rust, standalone)
    let report =
        cortex_verify::proof::verify(&proof.bytes, &cortex_verify::proof::Options::default());
    let w1: Vec<String> = report
        .checks
        .iter()
        .filter(|c| c.id == "W1")
        .map(|c| format!("{} {}", c.status.label(), c.detail))
        .collect();
    println!("--- cortex-verify W1 lines\n{}", w1.join("\n"));
    assert!(
        w1.contains(&"OK DKIM signature of test.example: valid".to_string()),
        "{w1:?}"
    );
    assert!(
        w1.contains(&"OK co-signature of Anna: valid".to_string()),
        "{w1:?}"
    );
    assert!(!report
        .checks
        .iter()
        .any(|c| c.status == cortex_verify::proof::Status::Fail));

    // one character of the mail changed, its hash in proof.json adjusted: the file list still
    // holds, the DKIM witness does not
    let unpacked = dir.path().join("unpacked");
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let p = unpacked.join(f.name().unwrap().as_ref());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut b).unwrap();
        std::fs::write(p, b).unwrap();
    }
    let mail_path = unpacked.join(&eml);
    let changed = String::from_utf8(std::fs::read(&mail_path).unwrap())
        .unwrap()
        .replace("4000 copies", "4001 copies");
    std::fs::write(&mail_path, &changed).unwrap();
    let pj = unpacked.join("proof.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&pj).unwrap()).unwrap();
    v["files"][&eml] = json!(hex::encode(cortex_verify::hash::sha256(changed.as_bytes())));
    std::fs::write(&pj, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    std::fs::copy(stranger.join("verify.py"), unpacked.join("verify.py")).unwrap();
    let (code, out) = stranger_verify_py(&unpacked, ".").unwrap();
    println!("--- verify.py on the changed mail\n{out}");
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("FAIL    W1  DKIM signature of test.example: recorded as valid"),
        "{out}"
    );
    assert!(out.contains("INVALID"), "{out}");
}
