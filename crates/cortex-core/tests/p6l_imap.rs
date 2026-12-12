//! Phase 6, item 19 (17 A, test 2 by IMAP; D-087 b3): IMAP, read only, against a fake IMAP server
//! on the loopback address that this test starts. No real account, no network. The server writes
//! down every command it gets; the test proves the client never sends one that could change the
//! mailbox, never sets `\Seen` (`BODY.PEEK[]`), reads only above its UID mark, and that the mails
//! land as the files do: sent = human, received = quoted without the body.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::activity::{self, imap, mail};
use cortex_core::ledger::Ledger;
use lessons_common::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const SENT: &str = "From: Lena <lena@test.example>\r\nTo: ann@other.example\r\nSubject: Print run\r\nDate: Tue, 1 Dec 2026 10:00:00 +0100\r\nMessage-ID: <imap-sent-1@test.example>\r\n\r\nHello Ann, the run is 4000 copies.\r\n";
const RECEIVED: &str = "From: Ann K <ann@other.example>\r\nTo: lena@test.example\r\nSubject: Re: Print run\r\nDate: Tue, 1 Dec 2026 11:00:00 +0100\r\nMessage-ID: <imap-reply-1@other.example>\r\n\r\nThanks, 4000 is fine. Private: my number is 079.\r\n";
const LATER: &str = "From: Bob <bob@x.example>\r\nTo: lena@test.example\r\nSubject: Paper\r\nDate: Wed, 2 Dec 2026 09:00:00 +0100\r\nMessage-ID: <imap-later@x.example>\r\n\r\nThe paper arrives Friday.\r\n";

/// A tiny `IMAP4rev1` server: one mailbox, fixed UIDs, a log of every command line.
fn fake_server(
    mails: Vec<(u64, &'static str)>,
    password: &'static str,
    sessions: usize,
) -> (u16, Arc<Mutex<Vec<String>>>, std::thread::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log2 = log.clone();
    let h = std::thread::spawn(move || {
        for _ in 0..sessions {
            let (s, _) = l.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            w.write_all(b"* OK [CAPABILITY IMAP4rev1] fake ready\r\n")
                .unwrap();
            let mut line = String::new();
            loop {
                line.clear();
                if r.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let l = line.trim_end().to_string();
                log2.lock().unwrap().push(l.clone());
                let (tag, cmd) = l.split_once(' ').unwrap();
                let up = cmd.to_uppercase();
                if up.starts_with("LOGIN") {
                    if cmd.contains(&format!("\"{password}\"")) {
                        w.write_all(format!("{tag} OK LOGIN done\r\n").as_bytes())
                            .unwrap();
                    } else {
                        w.write_all(
                            format!("{tag} NO [AUTHENTICATIONFAILED] wrong\r\n").as_bytes(),
                        )
                        .unwrap();
                    }
                } else if up.starts_with("EXAMINE") {
                    w.write_all(
                        format!(
                            "* {} EXISTS\r\n* OK [UIDVALIDITY 777] UIDs valid\r\n{tag} OK [READ-ONLY] EXAMINE done\r\n",
                            mails.len()
                        )
                        .as_bytes(),
                    )
                    .unwrap();
                } else if up.starts_with("UID SEARCH UID ") {
                    let from: u64 = up
                        .strip_prefix("UID SEARCH UID ")
                        .unwrap()
                        .split(':')
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap();
                    let mut hits: Vec<u64> =
                        mails.iter().map(|m| m.0).filter(|u| *u >= from).collect();
                    // RFC 3501: `n:*` includes the highest UID even when it is below n
                    if hits.is_empty() {
                        hits.push(mails.iter().map(|m| m.0).max().unwrap_or(0));
                    }
                    let list: Vec<String> = hits.iter().map(u64::to_string).collect();
                    w.write_all(
                        format!("* SEARCH {}\r\n{tag} OK SEARCH done\r\n", list.join(" "))
                            .as_bytes(),
                    )
                    .unwrap();
                } else if up.starts_with("UID FETCH ") {
                    let uid: u64 = up
                        .strip_prefix("UID FETCH ")
                        .unwrap()
                        .split(' ')
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap();
                    let (seq, body) = mails
                        .iter()
                        .enumerate()
                        .find(|(_, m)| m.0 == uid)
                        .map(|(i, m)| (i + 1, m.1))
                        .unwrap();
                    w.write_all(
                        format!(
                            "* {seq} FETCH (UID {uid} BODY[] {{{}}}\r\n{body})\r\n{tag} OK FETCH done\r\n",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .unwrap();
                } else if up.starts_with("LOGOUT") {
                    w.write_all(format!("* BYE\r\n{tag} OK LOGOUT done\r\n").as_bytes())
                        .unwrap();
                    break;
                } else {
                    w.write_all(format!("{tag} BAD unknown\r\n").as_bytes())
                        .unwrap();
                }
            }
        }
    });
    (port, log, h)
}

#[test]
fn imap_reads_only_peeks_and_imports_like_the_files() {
    let (port, log, h) = fake_server(vec![(11, SENT), (12, RECEIVED), (15, LATER)], "app-pass", 3);
    let a = imap::Account {
        host: "127.0.0.1".into(),
        port,
        user: "lena@test.example".into(),
        mailbox: "INBOX".into(),
    };
    // a wrong password: the server's refusal, nothing stored
    assert!(imap::connect_and_fetch(&a, "nope", None, 50).is_err());
    // first run: at most two messages, the third left for the next run
    let got = imap::connect_and_fetch(&a, "app-pass", None, 2).unwrap();
    assert_eq!(
        (got.uidvalidity, got.messages.len(), got.last_uid, got.left),
        (777, 2, 12, 1)
    );
    assert_eq!(got.messages[0], SENT.as_bytes());

    let env = bare();
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    let own = vec!["lena@test.example".to_string()];
    let opt = mail::MailImport {
        mailbox: std::path::Path::new(""),
        files: &[],
        own: &own,
        received_body: false,
        archive: None,
    };
    assert!(
        imap::store(&w, &l, &a, &got, &opt).is_err(),
        "the e-mail source is off by default"
    );
    activity::set_enabled(&w, &l, "email", true).unwrap();
    let s = imap::store(&w, &l, &a, &got, &opt).unwrap();
    assert_eq!(
        (s.mail.messages, s.mail.sent, s.mail.received, s.mail.new),
        (2, 1, 1, 2)
    );
    assert_eq!(imap::mark(&w, &a).unwrap(), Some((777, 12)));
    // second run: only above the mark
    let got2 = imap::connect_and_fetch(&a, "app-pass", imap::mark(&w, &a).unwrap(), 50).unwrap();
    assert_eq!((got2.messages.len(), got2.last_uid, got2.left), (1, 15, 0));
    imap::store(&w, &l, &a, &got2, &opt).unwrap();
    drop(w);
    h.join().unwrap();

    // sent = human in full, received = quoted with subject and sender only
    let rows = env.rows(
        "SELECT r.author, r.text, s.path_or_url FROM records r JOIN sources s ON s.id = r.source_id \
          WHERE s.kind = 'email' ORDER BY r.claimed_at",
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][0].as_str(), Some("human"));
    assert!(rows[0][1].as_str().unwrap().contains("4000 copies"));
    assert_eq!(rows[1][0].as_str(), Some("quoted"));
    assert!(!rows[1][1].as_str().unwrap().contains("079"));
    assert_eq!(
        rows[0][2].as_str(),
        Some("imap://lena@test.example@127.0.0.1/INBOX")
    );
    // the password is nowhere in the record
    assert_eq!(
        env.num(
            "SELECT count(*) FROM settings WHERE value LIKE '%app-pass%'",
            &[]
        ),
        0
    );

    // read only: every command is one of the five, the mailbox opened with EXAMINE, every fetch a PEEK
    let cmds = log.lock().unwrap().clone();
    assert!(cmds.len() > 3, "{cmds:?}");
    for c in &cmds {
        let verb = c.split_once(' ').unwrap().1.to_uppercase();
        assert!(
            imap::COMMANDS.iter().any(|k| verb.starts_with(k)),
            "unexpected command {c}"
        );
        for bad in [
            "STORE", "COPY", "MOVE", "EXPUNGE", "APPEND", "SELECT", "DELETE",
        ] {
            assert!(!verb.starts_with(bad), "{c}");
        }
        if verb.starts_with("UID FETCH") {
            assert!(verb.contains("BODY.PEEK[]"), "{c}");
        }
    }
    assert!(cmds
        .iter()
        .any(|c| c.to_uppercase().contains("EXAMINE \"INBOX\"")));
}

#[test]
fn a_non_loopback_host_never_goes_plain() {
    let a = imap::Account {
        host: "imap.invalid".into(),
        port: 143,
        user: "x".into(),
        mailbox: "INBOX".into(),
    };
    // no connection is made here (no network in the tests): the rule itself is what is checked
    assert!(!a.loopback());
}
