//! spec/04 §12–§14 and S0: discovery in an invented home, the hub's states and actions, the question
//! "Whose words are these?", Record Live gaps, export requests and the Downloads watcher.
//!
//! Every place these tests look at lies in a temporary folder that is filled from the invented
//! fixtures; the proof that nothing else is named or opened is `nothing_outside_the_invented_home`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::type_complexity,
    reason = "tests"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::{self, Db};
use cortex_core::discover::{self, Roots};
use cortex_core::downloads::{self, Arrival, Watcher};
use cortex_core::hub::{self, Action, Params, Status};
use cortex_core::ingest::{registry, run};
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::{exclude, live, verify};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich
const DAY: i64 = 86_400_000;

struct Env {
    dir: tempfile::TempDir,
    home: PathBuf,
    roots: Roots,
    db: Db,
    clock: TestClock,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

/// An empty record and an invented home with the agent folders of the fixtures.
fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let f = fixtures();
    copy_dir(
        &f.join("claude_code/projects"),
        &home.join(".claude/projects"),
    );
    copy_dir(&f.join("codex_cli"), &home.join(".codex"));
    copy_dir(&f.join("gemini_cli/tmp"), &home.join(".gemini/tmp"));
    copy_dir(&f.join("antigravity"), &home.join(".gemini/antigravity"));
    copy_dir(
        &f.join("windsurf/codeium/windsurf"),
        &home.join(".codeium/windsurf"),
    );
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    Env {
        roots: Roots::under(&home),
        dir,
        home,
        db,
        clock,
    }
}

/// Run `f` in a write transaction with the ledger, as the daemon does.
fn write<T>(env: &Env, f: impl FnOnce(&Connection, &Ledger<'_>) -> T) -> T {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let out = f(&tx, &l);
    tx.commit().unwrap();
    out
}

fn scan(env: &Env) -> discover::ScanReport {
    write(env, |c, _| {
        discover::scan(c, &env.roots, env.clock.now_ms()).unwrap()
    })
}

fn source(env: &Env, kind: &str) -> hub::Source {
    let r = env.db.reader().unwrap();
    hub::list(&r)
        .unwrap()
        .into_iter()
        .find(|s| s.kind == kind)
        .unwrap_or_else(|| panic!("no source of kind {kind}"))
}

fn act(env: &Env, id: &str, a: Action, p: &Params) -> cortex_core::Result<hub::Outcome> {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let out = hub::act(&tx, &l, id, a, p);
    if out.is_ok() {
        tx.commit().unwrap();
    }
    out
}

fn ok(env: &Env, id: &str, a: Action) -> hub::Outcome {
    act(env, id, a, &Params::default()).unwrap()
}

/// What the daemon's worker does with the next job.
fn work(env: &Env) -> Option<jobs::Job> {
    let job = {
        let w = env.db.writer();
        let job = jobs::claim(&w, "test", env.clock.now_ms()).unwrap()?;
        hub::job_started(&w, &job).unwrap();
        job
    };
    match job.kind.as_str() {
        "import_path" => {
            hub::run_import_job(&env.db, &env.clock, &job).unwrap();
        }
        "import_source" => {
            run::run_backlog(&env.db, &env.clock, &job.id).unwrap();
            let w = env.db.writer();
            hub::job_ended(&w, &job.id, env.clock.now_ms()).unwrap();
        }
        "apply_exclusion" => {
            exclude::run_apply_job(&env.db, &env.clock, &job.id).unwrap();
        }
        "not_mine" => {
            cortex_core::not_mine::run_job(&env.db, &env.clock, &job.id).unwrap();
        }
        other => panic!("unexpected job {other}"),
    }
    Some(job)
}

fn count(env: &Env, sql: &str) -> i64 {
    env.db
        .reader()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

fn green(env: &Env) {
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

// ------------------------------------------------------------------------------------------------
// the safety rule
// ------------------------------------------------------------------------------------------------

/// With `CORTEX_DISCOVERY_HOME` set, the description of places names only paths under it, whatever
/// else the environment says; discovery writes only such paths; and a link inside the invented home
/// does not lead a scan out of it.
#[test]
fn nothing_outside_the_invented_home() {
    let env = env();
    let outside = env.dir.path().join("real-home");
    std::fs::create_dir_all(outside.join(".codex/sessions")).unwrap();
    std::fs::write(
        outside.join(".codex/sessions/rollout-2026-01-01T00-00-00-x.jsonl"),
        "{}\n",
    )
    .unwrap();
    let home = env.home.clone();
    let real = outside.clone();
    let roots = Roots::from_lookup(&move |k: &str| match k {
        discover::HOME_ENV => Some(home.clone().into_os_string()),
        "HOME" => Some(real.clone().into_os_string()),
        "CODEX_HOME" => Some(real.join(".codex").into_os_string()),
        "CLAUDE_CONFIG_DIR" => Some(real.join(".claude").into_os_string()),
        "CORTEX_CLAUDE_ROOT" => Some(real.join("projects").into_os_string()),
        _ => None,
    });
    assert!(roots.invented);
    assert_eq!(roots, {
        let mut r = Roots::under(&env.home);
        r.invented = true;
        r
    });
    assert!(roots.all_under(&env.home));
    assert!(roots.paths().iter().all(|p| !p.starts_with(&outside)));
    assert!(!roots.allows(&outside.join(".codex")));

    // a link from inside the invented home to the outside is not followed (Unix: Windows needs a
    // developer setting for links)
    #[cfg(unix)]
    {
        let before = discover::count_files("codex_cli", roots.agent("codex_cli").unwrap());
        std::os::unix::fs::symlink(
            outside.join(".codex/sessions"),
            env.home.join(".codex/sessions/elsewhere"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            outside.join(".codex/sessions/rollout-2026-01-01T00-00-00-x.jsonl"),
            env.home
                .join(".codex/sessions/rollout-2026-01-01T00-00-00-link.jsonl"),
        )
        .unwrap();
        assert_eq!(
            discover::count_files("codex_cli", roots.agent("codex_cli").unwrap()),
            before
        );
    }

    write(&env, |c, _| discover::scan(c, &roots, T0).unwrap());
    let r = env.db.reader().unwrap();
    let sources = hub::list(&r).unwrap();
    assert_eq!(sources.len(), 5);
    for s in &sources {
        let p = PathBuf::from(s.path.clone().unwrap());
        assert!(p.starts_with(&env.home), "{} lies outside", p.display());
        assert!(roots.allows(&p));
    }
    // a description without places finds nothing and looks at nothing
    let none = Roots::none();
    assert_eq!(
        discover::candidates(&none, &discover::Factors::default()).len(),
        0
    );
    let mut w = Watcher::new();
    assert_eq!(w.poll(&env.db, &env.clock, &none).unwrap().len(), 0);
}

// ------------------------------------------------------------------------------------------------
// S0
// ------------------------------------------------------------------------------------------------

#[test]
fn discovery_finds_and_estimates_and_reads_nothing() {
    let env = env();
    let entries_before = count(&env, "SELECT count(*) FROM ledger_entries");
    let rep = scan(&env);
    assert_eq!(rep.found.len(), 5);
    assert_eq!(rep.updated.len() + rep.missing.len(), 0);
    let kinds: Vec<String> = {
        let r = env.db.reader().unwrap();
        hub::list(&r).unwrap().into_iter().map(|s| s.kind).collect()
    };
    assert_eq!(
        kinds,
        [
            "claude_code",
            "codex_cli",
            "gemini_cli",
            "antigravity",
            "windsurf"
        ]
    );
    let cc = source(&env, "claude_code");
    assert_eq!(cc.status, Status::Discovered);
    assert_eq!(cc.group, "ai_agents");
    assert_eq!(cc.label, "Claude Code");
    assert_eq!(cc.actions, ["bring-in", "keep-out", "later"]);
    assert!(cc.live_capable && !cc.watch);
    let est = cc.estimate.clone().unwrap();
    // s1, s2_partial, s4_denied, s5_command and the sub-agent file of s3
    let sessions = discover::count_files("claude_code", &env.home.join(".claude/projects"));
    assert_eq!(est["files"].as_u64().unwrap(), sessions.0);
    assert!(sessions.0 >= 5 && sessions.1 > 0);
    assert_eq!(est["unit"], "sessions");
    // 04 §17.3: 42 records per 100 KB of JSONL
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let expected = (sessions.1 as f64 * 42.0 / 100_000.0).round() as u64;
    assert_eq!(est["records"].as_u64().unwrap(), expected);
    let label = est["label"].as_str().unwrap();
    assert!(
        label.starts_with(&format!("{} sessions · ~{expected} entries · ", sessions.0)),
        "{label}"
    );
    // a kind without a factor in 04 §17.3 says only what was counted
    let ag = source(&env, "antigravity");
    assert_eq!(ag.estimate.unwrap()["label"], "3 files");
    assert_eq!(source(&env, "gemini_cli").estimate.unwrap()["files"], 3);

    // nothing was read into the record: no records, no jobs, no ledger entry
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 0);
    assert_eq!(count(&env, "SELECT count(*) FROM jobs"), 0);
    assert_eq!(
        count(&env, "SELECT count(*) FROM ledger_entries"),
        entries_before
    );

    // known sources are only refreshed
    let again = scan(&env);
    assert_eq!(again.found.len(), 0);
    assert_eq!(again.updated.len(), 5);
    assert_eq!(count(&env, "SELECT count(*) FROM sources"), 5);
}

#[test]
fn a_folder_that_disappears_is_missing_and_comes_back() {
    let env = env();
    scan(&env);
    let id = source(&env, "windsurf").id;
    let gone = env.home.join(".codeium/windsurf");
    let parked = env.dir.path().join("parked");
    std::fs::rename(&gone, &parked).unwrap();
    assert_eq!(scan(&env).missing, std::slice::from_ref(&id));
    let s = source(&env, "windsurf");
    assert_eq!(s.status, Status::Missing);
    assert_eq!(s.actions, ["locate", "remove"]);
    std::fs::rename(&parked, &gone).unwrap();
    assert_eq!(scan(&env).back, std::slice::from_ref(&id));
    assert_eq!(source(&env, "windsurf").status, Status::Discovered);
    // "Remove from list" takes the row out of the hub, nothing else
    std::fs::rename(&gone, &parked).unwrap();
    scan(&env);
    ok(&env, &id, Action::Remove);
    let r = env.db.reader().unwrap();
    assert!(hub::list(&r).unwrap().iter().all(|s| s.id != id));
    assert_eq!(hub::get(&r, &id).unwrap().status, Status::Removed);
}

// ------------------------------------------------------------------------------------------------
// §13.2
// ------------------------------------------------------------------------------------------------

#[test]
fn an_action_the_state_does_not_allow_is_refused() {
    let env = env();
    scan(&env);
    let id = source(&env, "codex_cli").id;
    for a in [
        Action::Pause,
        Action::Resume,
        Action::Cancel,
        Action::StopWatching,
        Action::Watch,
        Action::ImportAgain,
        Action::Whose,
        Action::Locate,
        Action::Remove,
    ] {
        let e = act(&env, &id, a, &Params::default())
            .unwrap_err()
            .to_string();
        assert!(e.contains(hub::NOT_ALLOWED), "{a:?}: {e}");
    }
    assert_eq!(source(&env, "codex_cli").status, Status::Discovered);
    assert_eq!(count(&env, "SELECT count(*) FROM jobs"), 0);
    assert!(matches!(
        act(
            &env,
            "src_01JABCDEFGHJKMNPQRSTVWXYZ0",
            Action::BringIn,
            &Params::default()
        ),
        Err(cortex_core::Error::NotFound(_))
    ));
}

#[test]
fn later_comes_back_twice_then_stays_quiet() {
    let env = env();
    scan(&env);
    let id = source(&env, "gemini_cli").id;
    let tick = |env: &Env| write(env, |c, _| hub::tick(c, env.clock.now_ms()).unwrap());
    for round in 0..3 {
        let o = ok(&env, &id, Action::Later);
        assert_eq!(o.source.status, Status::Later);
        let until = o.source.later_until.unwrap();
        // default: seven days
        assert!((until - env.clock.now_ms() - hub::LATER_MS).abs() < 1_000);
        assert_eq!(o.source.actions, ["bring-in", "keep-out"]);
        assert_eq!(tick(&env).len(), 0, "not due yet");
        env.clock.advance(7 * DAY + 1_000);
        let changed = tick(&env);
        if round < 2 {
            assert_eq!(changed, std::slice::from_ref(&id));
            assert_eq!(source(&env, "gemini_cli").status, Status::Discovered);
        } else {
            // asked twice already: it stays in the list without asking again
            assert_eq!(changed.len(), 0);
            let s = source(&env, "gemini_cli");
            assert_eq!((s.status, s.later_until), (Status::Later, None));
        }
    }
    // an explicit date
    let id = source(&env, "codex_cli").id;
    let until = env.clock.now_ms() + 3 * DAY;
    let p = Params {
        later_until: Some(until),
        ..Params::default()
    };
    assert_eq!(
        act(&env, &id, Action::Later, &p)
            .unwrap()
            .source
            .later_until,
        Some(until)
    );
    let past = Params {
        later_until: Some(T0 - 1),
        ..Params::default()
    };
    let id = source(&env, "antigravity").id;
    assert!(act(&env, &id, Action::Later, &past).is_err());
}

#[test]
fn bring_in_runs_the_import_job_and_ends_up_to_date() {
    let env = env();
    scan(&env);
    let id = source(&env, "codex_cli").id;
    let o = ok(&env, &id, Action::BringIn);
    assert_eq!(o.source.status, Status::Queued);
    assert_eq!(o.source.actions, ["pause", "cancel"]);
    let job_id = o.job.unwrap();
    {
        let r = env.db.reader().unwrap();
        let j = jobs::get(&r, &job_id).unwrap();
        assert_eq!(
            (j.kind.as_str(), j.priority),
            ("import_path", jobs::prio::USER_IMPORT)
        );
        assert_eq!(j.payload["source_id"], id.as_str());
        assert_eq!(j.payload["kind"], "codex_cli");
    }
    // the worker picks it up
    let job = {
        let w = env.db.writer();
        let job = jobs::claim(&w, "test", env.clock.now_ms())
            .unwrap()
            .unwrap();
        assert_eq!(hub::job_started(&w, &job).unwrap(), Some(id.clone()));
        job
    };
    assert_eq!(source(&env, "codex_cli").status, Status::Importing);
    env.clock.advance(5_000);
    let end = hub::run_import_job(&env.db, &env.clock, &job).unwrap();
    assert_eq!(end.status, Some(Status::UpToDate));
    assert!(end.stored);
    let s = source(&env, "codex_cli");
    assert_eq!(s.status, Status::UpToDate);
    // no live reader for this kind yet: "Watch for changes" is not offered
    assert_eq!(s.actions, ["import-again"]);
    assert!(s.records > 0);
    assert_eq!(s.stats["new"].as_u64().unwrap(), s.records);
    assert_eq!(s.stats["records"].as_u64().unwrap(), s.records);
    assert!(s.last_import_at.is_some() && s.error_code.is_none());
    assert_eq!(s.job.unwrap()["status"], "done");
    // every record lies under the hub's source row, and nothing was read from another place
    assert_eq!(
        count(&env, "SELECT count(DISTINCT source_id) FROM records"),
        1
    );
    // 04 §17.3: the factors follow the real result
    let learned = db::get_setting(&env.db.reader().unwrap(), "estimate_factors")
        .unwrap()
        .unwrap();
    assert!(learned["per_byte"]["codex_cli"].as_f64().unwrap() > 0.0);
    assert!(learned["per_minute"].as_f64().unwrap() > 0.0);

    // "Import again" is idempotent
    let o = ok(&env, &id, Action::ImportAgain);
    assert_eq!(o.source.status, Status::Queued);
    work(&env).unwrap();
    let again = source(&env, "codex_cli");
    assert_eq!(again.status, Status::UpToDate);
    assert_eq!(again.records, s.records);
    assert_eq!(again.stats["new"], 0);
    assert!(again.stats["duplicates"].as_u64().unwrap() > 0);
    green(&env);
}

#[test]
fn claude_code_backlog_then_watching_and_the_watch_switches() {
    let env = env();
    scan(&env);
    let root = env.home.join(".claude/projects");
    let id = source(&env, "claude_code").id;
    // found, no decision yet: the live watcher may not read it
    assert!(!write(&env, |c, _| hub::may_watch(c, "claude_code", &root)
        .unwrap()));
    let o = ok(&env, &id, Action::BringIn);
    assert_eq!(o.source.status, Status::Queued);
    assert!(o.source.watch);
    let r = env.db.reader().unwrap();
    let j = jobs::get(&r, o.job.as_ref().unwrap()).unwrap();
    assert_eq!(j.kind, "import_source");
    assert_eq!(j.payload["root"].as_str(), root.to_str());
    drop(r);
    // the backlog comes first
    assert!(!write(&env, |c, _| hub::may_watch(c, "claude_code", &root)
        .unwrap()));
    work(&env).unwrap();
    let s = source(&env, "claude_code");
    assert_eq!(s.status, Status::Watching);
    assert_eq!(s.actions, ["stop-watching", "import-again", "pause"]);
    assert!(s.records > 0 && s.estimate.is_some());
    let may = |env: &Env| write(env, |c, _| hub::may_watch(c, "claude_code", &root).unwrap());
    assert!(may(&env));

    assert_eq!(
        ok(&env, &id, Action::StopWatching).source.status,
        Status::UpToDate
    );
    assert!(!may(&env));
    assert_eq!(ok(&env, &id, Action::Watch).source.status, Status::Watching);
    assert!(may(&env));

    // pausing a watched source stops the watcher; resuming catches up with a backlog job first
    assert_eq!(ok(&env, &id, Action::Pause).source.status, Status::Paused);
    assert!(!may(&env));
    let o = ok(&env, &id, Action::Resume);
    assert_eq!(o.source.status, Status::Queued);
    {
        let r = env.db.reader().unwrap();
        assert_eq!(
            jobs::get(&r, &o.job.unwrap()).unwrap().priority,
            jobs::prio::BACKLOG
        );
    }
    work(&env).unwrap();
    assert_eq!(source(&env, "claude_code").status, Status::Watching);
    assert_eq!(source(&env, "claude_code").records, s.records);

    // PATCH watch=false / true is the same pair of actions
    let patched = write(&env, |c, l| {
        hub::patch(c, l, &id, Some(false), None).unwrap()
    });
    assert_eq!((patched.status, patched.watch), (Status::UpToDate, false));
    // an import of a source that is not watched ends up to date, not watching
    ok(&env, &id, Action::ImportAgain);
    work(&env).unwrap();
    assert_eq!(source(&env, "claude_code").status, Status::UpToDate);

    // a place the hub does not know is read as before (phase 1)
    assert!(write(&env, |c, _| {
        hub::may_watch(c, "claude_code", Path::new("/nowhere/else")).unwrap()
    }));
    green(&env);
}

/// A Claude Code folder that was imported before the hub existed (plain backlog job, no hub
/// action): its row says `watching` without the flag, and it is watched as before.
#[test]
fn a_source_imported_before_the_hub_stays_watched() {
    let env = env();
    let root = env.home.join(".claude/projects");
    let job = {
        let w = env.db.writer();
        let id = jobs::enqueue(
            &w,
            "import_source",
            &serde_json::json!({"root": root, "source": "claude_code"}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            T0,
        )
        .unwrap();
        jobs::claim(&w, "test", T0).unwrap().unwrap();
        id
    };
    run::run_backlog(&env.db, &env.clock, &job).unwrap();
    {
        let w = env.db.writer();
        assert_eq!(hub::job_ended(&w, &job, T0).unwrap(), None);
    }
    let may = |env: &Env| write(env, |c, _| hub::may_watch(c, "claude_code", &root).unwrap());
    assert!(may(&env));
    // a scan recognises the row instead of finding the folder a second time
    let rep = scan(&env);
    assert!(!rep
        .found
        .iter()
        .any(|id| *id == source(&env, "claude_code").id));
    let s = source(&env, "claude_code");
    assert_eq!((s.status, s.watch), (Status::Watching, true));
    assert!(s.estimate.is_some() && may(&env));
    // pause and resume, import again: it is watching again afterwards
    ok(&env, &s.id, Action::Pause);
    assert!(!may(&env));
    ok(&env, &s.id, Action::Resume);
    work(&env).unwrap();
    assert_eq!(source(&env, "claude_code").status, Status::Watching);
    ok(&env, &s.id, Action::ImportAgain);
    work(&env).unwrap();
    assert_eq!(source(&env, "claude_code").status, Status::Watching);
    assert!(may(&env));
}

#[test]
fn pause_resume_and_cancel_act_on_the_job() {
    let env = env();
    scan(&env);
    let id = source(&env, "codex_cli").id;
    let job = ok(&env, &id, Action::BringIn).job.unwrap();
    let status = |env: &Env| jobs::status(&env.db.reader().unwrap(), &job).unwrap();
    assert_eq!(ok(&env, &id, Action::Pause).source.status, Status::Paused);
    assert_eq!(status(&env), "paused");
    // a paused job is not picked up
    assert!(work(&env).is_none());
    let o = ok(&env, &id, Action::Resume);
    assert_eq!(
        (o.source.status, o.job.as_deref()),
        (Status::Queued, Some(job.as_str()))
    );
    assert_eq!(status(&env), "queued");
    // cancel before anything was read: back to the open question
    let o = ok(&env, &id, Action::Cancel);
    assert_eq!(o.source.status, Status::Discovered);
    assert_eq!(status(&env), "cancelled");
    assert!(work(&env).is_none());
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 0);

    // with entries already in: they stay (they are sealed); "Hide them" queues the hiding job
    ok(&env, &id, Action::BringIn);
    work(&env).unwrap();
    let n = source(&env, "codex_cli").records;
    assert!(n > 0);
    ok(&env, &id, Action::ImportAgain);
    let p = Params {
        hide: true,
        ..Params::default()
    };
    let o = act(&env, &id, Action::Cancel, &p).unwrap();
    assert_eq!(o.source.status, Status::Partial);
    assert_eq!(o.source.actions, ["import-again"]);
    assert_eq!(o.source.records, n);
    let hide = work(&env).unwrap();
    assert_eq!(hide.kind, "not_mine");
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE hidden = 0"),
        0
    );
    green(&env);
}

#[test]
fn keep_it_out_writes_the_rule_and_bring_in_after_all_takes_it_back() {
    let env = env();
    scan(&env);
    let id = source(&env, "codex_cli").id;
    let entries = count(&env, "SELECT count(*) FROM ledger_entries");
    let o = ok(&env, &id, Action::KeepOut);
    assert_eq!(o.source.status, Status::KeptOut);
    assert_eq!(o.source.actions, ["bring-in"]);
    let rule = o.rule.unwrap();
    assert!(o.job.is_none(), "nothing stored yet, nothing to hide");
    {
        let r = env.db.reader().unwrap();
        let stored = exclude::get_rule(&r, &rule).unwrap();
        assert_eq!(stored.rule, "source:codex_cli");
        assert_eq!((stored.action.as_str(), stored.enabled), ("keep-out", true));
    }
    // the rule is a ledger entry of its own (04 §10.3)
    assert_eq!(
        count(&env, "SELECT count(*) FROM ledger_entries"),
        entries + 1
    );
    // whatever route the source takes now, nothing of it is stored
    let report = registry::import_path(
        &env.db,
        &env.clock,
        &env.home.join(".codex"),
        Some("codex_cli"),
    )
    .unwrap();
    assert!(report.stats.excluded > 0);
    assert_eq!(report.stats.new, 0);
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 0);

    let o = ok(&env, &id, Action::BringIn);
    assert_eq!(o.source.status, Status::Queued);
    let rules = exclude::list_rules(&env.db.reader().unwrap()).unwrap();
    assert_eq!(rules.len(), 0);
    work(&env).unwrap();
    let s = source(&env, "codex_cli");
    assert_eq!(s.status, Status::UpToDate);
    assert!(s.records > 0);
    green(&env);
}

#[test]
fn keep_out_of_a_source_with_entries_hides_them_through_the_job() {
    let env = env();
    scan(&env);
    let id = source(&env, "gemini_cli").id;
    ok(&env, &id, Action::BringIn);
    work(&env).unwrap();
    let n = source(&env, "gemini_cli").records;
    assert!(n > 0);
    // back to a state that offers "Keep it out"
    ok(&env, &id, Action::ImportAgain);
    ok(&env, &id, Action::Cancel);
    write(&env, |c, _| {
        c.execute("UPDATE sources SET status = 'found' WHERE id = ?1", [&id])
            .unwrap()
    });
    let o = ok(&env, &id, Action::KeepOut);
    assert!(o.job.is_some());
    assert_eq!(work(&env).unwrap().kind, "apply_exclusion");
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        i64::try_from(n).unwrap()
    );
    // "Bring it in after all" brings them back
    ok(&env, &id, Action::BringIn);
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        0
    );
    green(&env);
}

#[test]
fn a_source_that_yields_nothing_never_ends_quietly() {
    let env = env();
    // a Codex folder without a single session
    std::fs::remove_dir_all(env.home.join(".codex")).unwrap();
    std::fs::create_dir_all(env.home.join(".codex/sessions")).unwrap();
    scan(&env);
    let s = source(&env, "codex_cli");
    assert_eq!(s.estimate.unwrap()["files"], 0);
    ok(&env, &s.id, Action::BringIn);
    let job = work(&env).unwrap();
    let s = source(&env, "codex_cli");
    assert_eq!(s.status, Status::Error);
    assert_eq!(s.error_code.as_deref(), Some("E_FORMAT_EMPTY"));
    assert!(s.error.unwrap().contains("nothing could be read"));
    assert_eq!(s.actions, ["import-again"]);
    let r = env.db.reader().unwrap();
    let j = jobs::get(&r, &job.id).unwrap();
    assert_eq!(
        (j.status.as_str(), j.error_code.as_deref()),
        ("failed", Some("E_FORMAT_EMPTY"))
    );
    drop(r);

    // Antigravity: the plans are read, the chats are in a format nobody can read yet
    let id = source(&env, "antigravity").id;
    ok(&env, &id, Action::BringIn);
    work(&env).unwrap();
    let s = source(&env, "antigravity");
    assert_eq!(s.status, Status::Partial);
    assert!(s.records > 0);
    assert_eq!(s.actions, ["import-again"]);

    // a folder that vanished between the click and the job
    let id = source(&env, "windsurf").id;
    ok(&env, &id, Action::BringIn);
    std::fs::remove_dir_all(env.home.join(".codeium/windsurf")).unwrap();
    work(&env).unwrap();
    let s = source(&env, "windsurf");
    assert_eq!(
        (s.status, s.error_code.as_deref()),
        (Status::Error, Some("E_NOT_FOUND"))
    );
}

// ------------------------------------------------------------------------------------------------
// §13.3
// ------------------------------------------------------------------------------------------------

fn add_notes(env: &Env, name: &str) -> hub::Source {
    let folder = env.dir.path().join(name);
    copy_dir(&fixtures().join("markdown/notes"), &folder);
    write(env, |c, _| {
        hub::add_path(c, &folder, Some("markdown"), env.clock.now_ms()).unwrap()
    })
}

fn authors(env: &Env, source: &str) -> Vec<(String, String, i64)> {
    let r = env.db.reader().unwrap();
    let mut st = r
        .prepare("SELECT speaker, author, count(*) FROM records WHERE source_id = ?1 GROUP BY 1, 2 ORDER BY 1, 2")
        .unwrap();
    let rows = st
        .query_map([source], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn whose_words_decides_the_author_of_what_is_imported() {
    let env = env();
    // "Someone else's": every entry is other / quoted
    let theirs = add_notes(&env, "articles");
    assert_eq!(theirs.status, Status::Discovered);
    assert!(theirs.asks_whose);
    let o = ok(&env, &theirs.id, Action::BringIn);
    assert_eq!(o.source.status, Status::AwaitingAuthorship);
    assert_eq!(o.source.actions, ["whose"]);
    assert!(o.job.is_none());
    // the question needs an answer, and a valid one
    assert!(act(&env, &theirs.id, Action::Whose, &Params::default()).is_err());
    let bad = Params {
        whose: Some("ours".into()),
        ..Params::default()
    };
    assert!(act(&env, &theirs.id, Action::Whose, &bad).is_err());
    let p = Params {
        whose: Some("others".into()),
        ..Params::default()
    };
    let o = act(&env, &theirs.id, Action::Whose, &p).unwrap();
    assert_eq!(
        (o.source.status, o.source.whose_words.as_str()),
        (Status::Queued, "others")
    );
    {
        let r = env.db.reader().unwrap();
        assert_eq!(
            jobs::get(&r, &o.job.unwrap()).unwrap().payload["whose"],
            "others"
        );
    }
    work(&env).unwrap();
    assert_eq!(source(&env, "markdown").status, Status::UpToDate);
    let got = authors(&env, &theirs.id);
    assert_ne!(got.len(), 0);
    assert!(
        got.iter().all(|(s, a, _)| s == "other" && a == "quoted"),
        "{got:?}"
    );

    // "Mine", given with the click itself: no question, every entry is user / human
    let mine = add_notes(&env, "notebook");
    let p = Params {
        whose: Some("mine".into()),
        ..Params::default()
    };
    let o = act(&env, &mine.id, Action::BringIn, &p).unwrap();
    assert_eq!(o.source.status, Status::Queued);
    work(&env).unwrap();
    let got = authors(&env, &mine.id);
    assert!(
        got.iter().all(|(s, a, _)| s == "user" && a == "human"),
        "{got:?}"
    );

    // "Mixed": mine, except the sections that name a source
    let mixed = add_notes(&env, "commonplace");
    let p = Params {
        whose: Some("mixed".into()),
        ..Params::default()
    };
    act(&env, &mixed.id, Action::BringIn, &p).unwrap();
    work(&env).unwrap();
    let got = authors(&env, &mixed.id);
    assert!(got.iter().any(|(_, a, _)| a == "human"), "{got:?}");

    // a later change counts for what comes next; the answer is not asked again
    let patched = write(&env, |c, l| {
        hub::patch(c, l, &mine.id, None, Some("mixed")).unwrap()
    });
    assert_eq!(patched.whose_words, "mixed");
    let o = ok(&env, &mine.id, Action::ImportAgain);
    let r = env.db.reader().unwrap();
    assert_eq!(
        jobs::get(&r, &o.job.unwrap()).unwrap().payload["whose"],
        "mixed"
    );
    drop(r);
    // kinds outside the list of §13.3 are not asked
    scan(&env);
    assert!(!source(&env, "codex_cli").asks_whose);
    green(&env);
}

// ------------------------------------------------------------------------------------------------
// §12
// ------------------------------------------------------------------------------------------------

fn gap_rows(env: &Env) -> Vec<(i64, Option<i64>, String, Option<i64>, Option<i64>)> {
    let r = env.db.reader().unwrap();
    let mut st = r
        .prepare(
            "SELECT started_at, ended_at, reason, start_seq, end_seq FROM live_gaps ORDER BY id",
        )
        .unwrap();
    let rows = st
        .query_map([], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn record_live_is_off_until_switched_on_and_off_is_a_dated_gap() {
    let env = env();
    {
        let r = env.db.reader().unwrap();
        assert!(!live::is_on(&r).unwrap());
        assert!(!live::is_recording(&r).unwrap());
        // push doors answer record_live_off
        assert_eq!(
            live::accepts_push(&r).unwrap_err().to_string(),
            "invalid: record_live_off"
        );
        assert_eq!(live::state(&r).unwrap()["on"], false);
    }
    write(&env, |c, l| live::set(c, l, true, "user").unwrap());
    assert_eq!(gap_rows(&env).len(), 0);
    assert!(live::accepts_push(&env.db.reader().unwrap()).is_ok());
    let off_at = env.clock.now_ms();
    write(&env, |c, l| live::set(c, l, false, "user").unwrap());
    let gaps = gap_rows(&env);
    assert_eq!(gaps.len(), 1);
    assert!(gaps[0].1.is_none() && gaps[0].2 == "user");
    assert!((gaps[0].0 - off_at).abs() < 1_000);
    let st = live::state(&env.db.reader().unwrap()).unwrap();
    assert_eq!(st["open_gap"]["reason"], "user");
    env.clock.advance(5_412_000);
    let out = write(&env, |c, l| live::set(c, l, true, "user").unwrap());
    assert!((out["gap_seconds"].as_i64().unwrap() - 5_412).abs() <= 1);
    let gaps = gap_rows(&env);
    assert!(gaps[0].1.is_some() && gaps[0].4 > gaps[0].3);
    let listed = live::gaps(&env.db.reader().unwrap(), 10).unwrap();
    assert_eq!(listed.len(), 1);
    assert!((listed[0]["seconds"].as_i64().unwrap() - 5_412).abs() <= 1);
    green(&env);
}

#[test]
fn a_service_that_was_down_leaves_a_gap_from_the_last_heartbeat() {
    let env = env();
    // Record Live off: a stale heartbeat is no gap
    write(&env, |c, _| live::beat(c, T0).unwrap());
    env.clock.advance(10 * 60_000);
    assert_eq!(
        write(&env, |c, l| live::service_started(c, l).unwrap()),
        None
    );
    assert_eq!(gap_rows(&env).len(), 0);

    write(&env, |c, l| live::set(c, l, true, "user").unwrap());
    // a restart within two minutes: no gap
    env.clock.advance(90_000);
    assert_eq!(
        write(&env, |c, l| live::service_started(c, l).unwrap()),
        None
    );
    let beat = db::get_setting(&env.db.reader().unwrap(), "heartbeat")
        .unwrap()
        .unwrap()
        .as_i64()
        .unwrap();
    // down for an hour
    env.clock.advance(3_600_000);
    let entries = count(&env, "SELECT count(*) FROM ledger_entries");
    let secs = write(&env, |c, l| live::service_started(c, l).unwrap()).unwrap();
    assert!((secs - 3_600).abs() <= 1);
    let gaps = gap_rows(&env);
    assert_eq!(gaps.len(), 1);
    let (started, ended, reason, start_seq, end_seq) = gaps[0].clone();
    assert_eq!(started, beat, "the gap reaches back to the last heartbeat");
    assert_eq!(reason, "service_down");
    assert!((ended.unwrap() - started - 3_600_000).abs() < 1_000);
    // two entries in the ledger: the pause (dated back) and the return
    assert_eq!(
        count(&env, "SELECT count(*) FROM ledger_entries"),
        entries + 2
    );
    assert_eq!(end_seq.unwrap(), start_seq.unwrap() + 1);
    // Record Live stays on, and the heartbeat is fresh again
    assert!(live::is_recording(&env.db.reader().unwrap()).unwrap());
    assert_eq!(
        write(&env, |c, l| live::service_started(c, l).unwrap()),
        None
    );
    green(&env);
}

#[test]
fn low_disk_space_pauses_recording_with_a_gap() {
    let env = env();
    let gib = live::LOW_DISK_BYTES;
    let check = |env: &Env, free| write(env, |c, l| live::disk_check(c, l, free).unwrap());
    // off: nothing to pause
    assert_eq!(check(&env, Some(1)), None);
    write(&env, |c, l| live::set(c, l, true, "user").unwrap());
    assert_eq!(check(&env, Some(5 * gib)), None);
    assert_eq!(check(&env, None), None, "unknown is not low");
    assert_eq!(check(&env, Some(gib - 1)), Some(live::DiskChange::Paused));
    assert_eq!(
        check(&env, Some(gib - 1)),
        None,
        "one gap, not one per minute"
    );
    {
        let r = env.db.reader().unwrap();
        assert!(
            live::is_on(&r).unwrap(),
            "the switch stays where the person put it"
        );
        assert!(!live::is_recording(&r).unwrap());
        assert!(live::accepts_push(&r).is_err());
        let st = live::state(&r).unwrap();
        assert_eq!(st["paused_by"], "low_disk");
        assert_eq!(st["recording"], false);
    }
    let gaps = gap_rows(&env);
    assert_eq!(
        (gaps.len(), gaps[0].2.as_str(), gaps[0].1),
        (1, "low_disk", None)
    );
    env.clock.advance(120_000);
    assert_eq!(check(&env, Some(2 * gib)), Some(live::DiskChange::Resumed));
    assert!(live::is_recording(&env.db.reader().unwrap()).unwrap());
    assert!(gap_rows(&env)[0].1.is_some());

    // switched off by the person while paused for space: the open gap goes on, on closes it
    check(&env, Some(1));
    write(&env, |c, l| live::set(c, l, false, "user").unwrap());
    assert_eq!(gap_rows(&env).len(), 2);
    write(&env, |c, l| live::set(c, l, true, "user").unwrap());
    let gaps = gap_rows(&env);
    assert!(gaps.iter().all(|g| g.1.is_some()));
    assert!(live::is_recording(&env.db.reader().unwrap()).unwrap());
    assert_eq!(live::parse_df("Filesystem 1024-blocks Used Available Capacity\n/dev/disk3s5 971350180 612345678 2048 99% /\n"), Some(2048 * 1024));
    assert_eq!(live::parse_df("nonsense"), None);
    green(&env);
}

// ------------------------------------------------------------------------------------------------
// §14
// ------------------------------------------------------------------------------------------------

fn poll(env: &Env, w: &mut Watcher) -> Vec<Arrival> {
    w.poll(&env.db, &env.clock, &env.roots).unwrap()
}

/// Two looks, more than three seconds apart: the first sees the size, the second that it stood still.
fn settle(env: &Env, w: &mut Watcher) -> Vec<Arrival> {
    assert!(
        poll(env, w).is_empty(),
        "a new file is not taken at first sight"
    );
    env.clock.advance(downloads::SETTLE_MS + 100);
    poll(env, w)
}

#[test]
fn a_requested_export_is_brought_in_when_it_arrives() {
    let env = env();
    let r = env.db.reader().unwrap();
    assert!(!downloads::armed(&r).unwrap(), "off until asked");
    drop(r);
    let req = write(&env, |c, _| {
        downloads::request(c, "chatgpt", env.clock.now_ms()).unwrap()
    });
    assert!(!req.already);
    assert_eq!(req.request.status, "waiting");
    assert_eq!(req.request.expires_at - req.request.requested_at, 14 * DAY);
    assert_eq!(
        req.service.url,
        "https://chatgpt.com/#settings/DataControls"
    );
    assert!(req.service.steps.len() >= 3);
    let src = source(&env, "chatgpt_export");
    assert_eq!(
        (src.id.as_str(), src.status),
        (req.source_id.as_str(), Status::ExportRequested)
    );
    assert!(src.path.is_none());
    assert_eq!(src.actions.len(), 0);
    // asking twice is one request
    let twice = write(&env, |c, _| {
        downloads::request(c, "chatgpt", env.clock.now_ms()).unwrap()
    });
    assert!(twice.already && twice.request.id == req.request.id);
    assert_eq!(count(&env, "SELECT count(*) FROM export_requests"), 1);
    assert!(downloads::armed(&env.db.reader().unwrap()).unwrap());
    assert!(write(&env, |c, _| downloads::request(c, "notion", T0)).is_err());

    let mut w = Watcher::new();
    assert_eq!(poll(&env, &mut w).len(), 0);
    // the browser is still writing
    let dl = env.home.join("Downloads");
    std::fs::copy(
        fixtures().join("chatgpt_export/v2.zip"),
        dl.join("export.zip.crdownload"),
    )
    .unwrap();
    env.clock.advance(10_000);
    assert_eq!(settle(&env, &mut w).len(), 0);
    assert_eq!(count(&env, "SELECT count(*) FROM seen_downloads"), 0);
    // done
    let file = dl.join("chatgpt-2026-12-01.zip");
    std::fs::rename(dl.join("export.zip.crdownload"), &file).unwrap();
    let got = settle(&env, &mut w);
    assert_eq!(got.len(), 1);
    let Arrival::Imported {
        request,
        service,
        source_id,
        job,
        path,
    } = &got[0]
    else {
        panic!("{got:?}");
    };
    assert_eq!((*request, *service), (req.request.id, "ChatGPT"));
    assert_eq!(
        source_id, &req.source_id,
        "the request's source carries on with the file"
    );
    assert_eq!(path, &file.to_string_lossy());
    {
        let r = env.db.reader().unwrap();
        let m = downloads::get_request(&r, req.request.id).unwrap();
        assert_eq!(m.status, "matched");
        assert_eq!(m.matched_path.as_deref(), Some(path.as_str()));
        assert_eq!(m.job_id.as_deref(), Some(job.as_str()));
        assert!(!downloads::armed(&r).unwrap(), "nothing left to wait for");
        let seen = downloads::seen(&r, 10).unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["kind"], "chatgpt_export");
    }
    assert_eq!(source(&env, "chatgpt_export").status, Status::Queued);
    assert_eq!(work(&env).unwrap().id, *job);
    let s = source(&env, "chatgpt_export");
    assert_eq!(s.status, Status::UpToDate);
    assert!(s.records > 0);
    assert_eq!(s.path.as_deref(), Some(path.as_str()));
    // the file stays where it is
    assert!(file.is_file());

    // the same file is never reported twice, also under another name
    write(&env, |c, _| downloads::set_watch(c, true, T0).unwrap());
    std::fs::copy(&file, dl.join("copy of export.zip")).unwrap();
    assert_eq!(settle(&env, &mut w).len(), 0);
    assert!(
        settle(&env, &mut Watcher::new()).is_empty(),
        "also after a restart"
    );
    assert_eq!(count(&env, "SELECT count(*) FROM seen_downloads"), 1);
    green(&env);
}

#[test]
fn an_export_nobody_asked_for_is_only_offered() {
    let env = env();
    let dl = env.home.join("Downloads");
    let mut w = Watcher::new();
    std::fs::copy(
        fixtures().join("claude_export/data.zip"),
        dl.join("data.zip"),
    )
    .unwrap();
    // things in Downloads that are no export: never opened, never remembered
    std::fs::write(dl.join("holiday.pdf"), b"%PDF-1.7 not for CORTEX").unwrap();
    std::fs::write(dl.join("diary.md"), b"# Diary\n\nprivate").unwrap();
    std::fs::write(dl.join("renamed.zip"), b"%PDF-1.7 a PDF with a wrong name").unwrap();
    std::fs::write(dl.join("settings.json"), b"{\"theme\": \"dark\"}").unwrap();
    std::fs::write(dl.join(".DS_Store"), b"\0\0\0\x01Bud1").unwrap();
    write(&env, |c, _| downloads::set_watch(c, true, T0).unwrap());
    assert!(downloads::armed(&env.db.reader().unwrap()).unwrap());
    let got = settle(&env, &mut w);
    assert_eq!(got.len(), 1, "{got:?}");
    let Arrival::Offered {
        kind,
        source_id,
        path,
    } = &got[0]
    else {
        panic!("{got:?}");
    };
    assert_eq!(*kind, "claude_export");
    assert_eq!(path, &dl.join("data.zip").to_string_lossy());
    let s = source(&env, "claude_export");
    assert_eq!(
        (s.id.as_str(), s.status),
        (source_id.as_str(), Status::Discovered)
    );
    assert_eq!(s.group, "exports");
    assert_eq!(s.actions, ["bring-in", "keep-out", "later"]);
    // nothing happens without a click
    assert_eq!(count(&env, "SELECT count(*) FROM jobs"), 0);
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 0);
    // remembered: the export, and the JSON that was opened and is no export; not the others
    let seen = downloads::seen(&env.db.reader().unwrap(), 10).unwrap();
    let mut names: Vec<(String, bool)> = seen
        .iter()
        .map(|s| {
            (
                Path::new(s["path"].as_str().unwrap())
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                s["kind"].is_null(),
            )
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ("data.zip".to_string(), false),
            ("settings.json".to_string(), true)
        ]
    );
    assert_eq!(settle(&env, &mut w).len(), 0);

    // the click
    ok(&env, source_id, Action::BringIn);
    work(&env).unwrap();
    assert_eq!(source(&env, "claude_export").status, Status::UpToDate);

    // an unpacked Takeout folder is recognised as a folder
    copy_dir(
        &fixtures().join("gemini_takeout/Takeout"),
        &dl.join("Takeout"),
    );
    let got = settle(&env, &mut w);
    assert!(
        matches!(
            got.as_slice(),
            [Arrival::Offered {
                kind: "gemini_takeout",
                ..
            }]
        ),
        "{got:?}"
    );

    // watching off and no request: the folder is not looked at
    write(&env, |c, _| downloads::set_watch(c, false, T0).unwrap());
    assert!(!downloads::armed(&env.db.reader().unwrap()).unwrap());
    green(&env);
}

#[test]
fn requests_expire_can_be_cancelled_and_take_a_file_by_hand() {
    let env = env();
    let now = |env: &Env| env.clock.now_ms();
    // expiry after 14 days
    let req = write(&env, |c, _| {
        downloads::request(c, "gemini", now(&env)).unwrap()
    });
    env.clock.advance(13 * DAY);
    assert_eq!(
        write(&env, |c, _| downloads::expire(c, now(&env)).unwrap()).len(),
        0
    );
    env.clock.advance(DAY + 1_000);
    assert_eq!(
        write(&env, |c, _| downloads::expire(c, now(&env)).unwrap()),
        [req.request.id]
    );
    let s = source(&env, "gemini_takeout");
    assert_eq!(s.status, Status::RequestExpired);
    assert_eq!(s.actions, ["remove"]);
    assert!(!downloads::armed(&env.db.reader().unwrap()).unwrap());
    // "Request again"
    let again = write(&env, |c, _| {
        downloads::again(c, req.request.id, now(&env)).unwrap()
    });
    assert!(again.request.id != req.request.id && again.request.status == "waiting");
    assert_eq!(again.source_id, req.source_id);
    assert_eq!(
        source(&env, "gemini_takeout").status,
        Status::ExportRequested
    );
    // "Cancel request": the row leaves the list
    let c = write(&env, |c, _| downloads::cancel(c, again.request.id).unwrap());
    assert_eq!(c.status, "cancelled");
    assert_eq!(hub::list(&env.db.reader().unwrap()).unwrap().len(), 0);
    assert!(write(&env, |c, _| downloads::cancel(c, again.request.id)).is_err());

    // "I have the file"
    let req = write(&env, |c, _| {
        downloads::request(c, "claude", now(&env)).unwrap()
    });
    let wrong = fixtures().join("chatgpt_export/v2.zip");
    let e = write(&env, |c, _| {
        downloads::have_file(c, req.request.id, &wrong, T0)
    })
    .unwrap_err()
    .to_string();
    assert!(e.contains("E_FORMAT_UNKNOWN"), "{e}");
    let right = env.dir.path().join("claude.zip");
    std::fs::copy(fixtures().join("claude_export/data.zip"), &right).unwrap();
    let (src, job) = write(&env, |c, _| {
        downloads::have_file(c, req.request.id, &right, now(&env)).unwrap()
    });
    assert_eq!(src, req.source_id);
    assert_eq!(work(&env).unwrap().id, job);
    assert_eq!(source(&env, "claude_export").status, Status::UpToDate);
    let r = env.db.reader().unwrap();
    assert_eq!(
        downloads::get_request(&r, req.request.id).unwrap().status,
        "matched"
    );
    assert_eq!(downloads::requests(&r).unwrap().len(), 3);
}
