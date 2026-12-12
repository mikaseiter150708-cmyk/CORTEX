//! Auto folders (05 §17.1–§17.4): stable folders without any model, the running assignment over stored
//! vectors, names from a model through the call wrapper, what a person did stays, merge and undo.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::missing_panics_doc,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::chunks::chunk_pending;
use cortex_core::embed::{embed_pending, EmbedRun, FakeEmbedder};
use cortex_core::folders::{self, run_assign_job, Deps};
use cortex_core::inbox;
use cortex_core::jobs;
use lessons_common::{bare, Env, Words, T0};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const RIOT: [&str; 8] = [
    "hangar", "plane", "riot", "turret", "monster", "roblox", "crate", "wing",
];
const PRICING: [&str; 8] = [
    "pricing", "unifolio", "tier", "seat", "discount", "invoice", "annual", "checkout",
];
const RUNNING: [&str; 8] = [
    "halbmarathon",
    "pace",
    "intervals",
    "trainingsplan",
    "laufen",
    "schuhe",
    "puls",
    "strecke",
];

/// Six words of a vocabulary, a different cut for every message.
fn line(vocab: &[&str], at: usize) -> String {
    (0..6)
        .map(|k| vocab[(at + k) % vocab.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// `n` invented conversations about one subject: three messages of the person, one answer.
fn topic(env: &Env, name: &str, vocab: &[&str], n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            let a: &'static str = Box::leak(line(vocab, i).into_boxed_str());
            let b: &'static str = Box::leak(line(vocab, i + 3).into_boxed_str());
            let c: &'static str = Box::leak(line(vocab, i + 5).into_boxed_str());
            let title: &'static str = Box::leak(format!("{name}-{i:02}").into_boxed_str());
            env.talk(
                title,
                None,
                T0,
                &[("user", a), ("assistant", "ok"), ("user", b), ("user", c)],
                false,
            )
        })
        .collect()
}

fn three_topics(env: &Env) -> (Vec<String>, Vec<String>, Vec<String>) {
    let a = topic(env, "riot", &RIOT, 7);
    let b = topic(env, "pricing", &PRICING, 7);
    let c = topic(env, "running", &RUNNING, 7);
    env.talk(
        "stray-one",
        None,
        T0,
        &[
            ("user", "zebra quartz violin umbrella lantern meadow"),
            ("assistant", "ok"),
            ("user", "zebra quartz violin umbrella lantern meadow"),
            ("user", "zebra quartz violin umbrella lantern meadow"),
        ],
        false,
    );
    env.talk(
        "stray-two",
        None,
        T0,
        &[
            ("user", "pepper anchor glacier trumpet walnut harbor"),
            ("assistant", "ok"),
            ("user", "pepper anchor glacier trumpet walnut harbor"),
            ("user", "pepper anchor glacier trumpet walnut harbor"),
        ],
        false,
    );
    (a, b, c)
}

fn assign(env: &Env, deps: &Deps<'_>, payload: &Value) -> Value {
    let job = env.queue("assign_folders", payload);
    run_assign_job(&env.db, &env.clock, &job, deps).unwrap()
}

/// Folder name → titles of its conversations.
fn shape(env: &Env) -> Vec<(String, Vec<String>)> {
    let w = env.db.writer();
    folders::list(&w)
        .unwrap()
        .into_iter()
        .map(|f| {
            let mut titles: Vec<String> = folders::members(&w, &f.id, 1_000, 0)
                .unwrap()
                .into_iter()
                .map(|m| {
                    w.query_row(
                        "SELECT title FROM conversations WHERE id = ?1",
                        [&m.object_id],
                        |r| r.get(0),
                    )
                    .unwrap()
                })
                .collect();
            titles.sort();
            (f.name, titles)
        })
        .collect()
}

fn folder_with(env: &Env, conversation: &str) -> String {
    folders::folder_of(&env.db.writer(), "conversation", conversation)
        .unwrap()
        .expect("the conversation has a folder")
}

#[test]
fn without_any_vectors_the_same_record_gives_the_same_folders() {
    let env = bare();
    let (a, b, c) = three_topics(&env);
    let before = env.originals();
    let st = assign(&env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(st["basis"], "lexical.v1");
    assert_eq!(
        (
            st["clusters"].as_u64(),
            st["folders_created"].as_u64(),
            st["filed"].as_u64()
        ),
        (Some(3), Some(3), Some(21)),
        "{st}"
    );
    let first = shape(&env);
    assert_eq!(first.len(), 3);
    for (vocab, convs, prefix) in [
        (&RIOT, &a, "riot"),
        (&PRICING, &b, "pricing"),
        (&RUNNING, &c, "running"),
    ] {
        let id = folder_with(&env, &convs[0]);
        let w = env.db.writer();
        let f = folders::get(&w, &id).unwrap();
        // the name: the two strongest words of what the person wrote there, capitalised
        let words: Vec<String> = f.name.split(' ').map(str::to_lowercase).collect();
        assert_eq!(words.len(), 2, "{}", f.name);
        assert!(
            words.iter().all(|x| vocab.contains(&x.as_str())),
            "{}",
            f.name
        );
        assert_eq!(
            (f.entry_count, f.created_by.as_str(), f.human),
            (7, "rules", false)
        );
        assert!(convs
            .iter()
            .all(|c| folders::folder_of(&w, "conversation", c)
                .unwrap()
                .as_deref()
                == Some(&id)));
        drop(w);
        let (_, titles) = first.iter().find(|(n, _)| *n == f.name).unwrap();
        assert!(titles.iter().all(|t| t.starts_with(prefix)));
    }
    // the two strays lie in the Inbox folder
    let w = env.db.writer();
    assert_eq!(folders::unfiled(&w, 10, 0).unwrap().len(), 2);
    drop(w);
    // one run row, no model; every assignment has a record behind it; no record was touched
    let run = env.run(st["run_id"].as_str().unwrap());
    assert_eq!(
        (
            run["step"].as_str(),
            run["mode"].as_str(),
            run["status"].as_str(),
            run["model"].is_null()
        ),
        (Some("assign_folders"), Some("no_ai"), Some("ok"), true)
    );
    assert_eq!(run["prompt_version"], "folder_ctfidf.v1");
    assert_eq!(
        env.num(
            "SELECT count(*) FROM folder_membership WHERE run_id IS NOT NULL AND confidence > 0.3",
            &[]
        ),
        21
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM provenance p JOIN records r ON r.id = p.record_id \
              WHERE p.object_type = 'folder_membership' AND r.conversation_id = p.object_id",
            &[]
        ),
        21
    );
    assert_eq!(env.originals(), before);

    // again: nothing new; and a full re-clustering finds the same folders (ids and names stay)
    let ids = env.rows("SELECT id, name FROM folders ORDER BY id");
    let st = assign(&env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(
        (st["folders_created"].as_u64(), st["assigned"].as_u64()),
        (Some(0), Some(0))
    );
    let st = assign(&env, &Deps::no_ai(&Words), &json!({"recluster": true}));
    assert_eq!(
        (
            st["folders_kept"].as_u64(),
            st["folders_created"].as_u64(),
            st["folders_dissolved"].as_u64()
        ),
        (Some(3), Some(0), Some(0)),
        "{st}"
    );
    assert_eq!(env.rows("SELECT id, name FROM folders ORDER BY id"), ids);
    assert_eq!(shape(&env), first);

    // a second record with the same content: the same folders
    let other = bare();
    three_topics(&other);
    assign(&other, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(shape(&other), first);
    env.verify_ok();
}

fn embed(env: &Env, fake: &FakeEmbedder) {
    {
        let w = env.db.writer();
        chunk_pending(&w, &Words, 10_000).unwrap();
    }
    embed_pending(&env.db, &env.clock, &EmbedRun::new(Some(fake), &Words)).unwrap();
}

#[test]
fn stored_vectors_cluster_and_a_new_conversation_joins_the_nearest_folder() {
    let env = bare();
    let fake = FakeEmbedder::new("fake-embed", 384);
    let (a, _, _) = three_topics(&env);
    embed(&env, &fake);
    let st = assign(&env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(st["basis"], "set:1");
    assert_eq!(
        (st["folders_created"].as_u64(), st["filed"].as_u64()),
        (Some(3), Some(21)),
        "{st}"
    );
    let riot = folder_with(&env, &a[0]);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM folder_centroids WHERE basis = 'set:1'",
            &[]
        ),
        3
    );

    // later: one more conversation about the game, and one about nothing known
    let more = topic(&env, "riot-later", &RIOT, 1).remove(0);
    let stray = env.talk(
        "stray-three",
        None,
        T0,
        &[
            ("user", "saffron compass ribbon thunder pebble orchard"),
            ("assistant", "ok"),
            ("user", "saffron compass ribbon thunder pebble orchard"),
        ],
        false,
    );
    embed(&env, &fake);
    let st = assign(&env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(
        (st["units"].as_u64(), st["assigned"].as_u64()),
        (Some(4), Some(1)),
        "{st}"
    );
    assert_eq!(folder_with(&env, &more), riot);
    let w = env.db.writer();
    let m = folders::members(&w, &riot, 100, 0).unwrap();
    assert_eq!(m.len(), 8);
    let joined = m.iter().find(|x| x.object_id == more).unwrap();
    assert!(joined.confidence.unwrap() >= 0.62 && joined.created_by == "ai");
    assert_eq!(
        folders::folder_of(&w, "conversation", &stray).unwrap(),
        None
    );
    assert_eq!(folders::get(&w, &riot).unwrap().entry_count, 8);
    drop(w);
    // a session that just ended is filed by name, without waiting for it to rest
    let live = topic(&env, "riot-live", &RIOT, 1).remove(0);
    embed(&env, &fake);
    let st = assign(&env, &Deps::no_ai(&Words), &json!({"conversation": live}));
    assert_eq!(
        (st["units"].as_u64(), st["assigned"].as_u64()),
        (Some(1), Some(1)),
        "{st}"
    );
    assert_eq!(folder_with(&env, &live), riot);
}

#[test]
fn a_model_names_the_folders_and_a_generic_name_is_sent_back() {
    let env = bare();
    let (a, b, c) = three_topics(&env);
    for conv in a.iter().chain(&b) {
        env.open_space(conv, "Studio", "all");
    }
    for conv in &c {
        env.open_space(conv, "Body", "none");
    }
    let (provider, _) = env.api();
    // first answer: a generic name (test 47) — second: a real name, and one cluster it is not sure about
    provider.push_text(
        &json!({"folders": [
            {"cluster": "c1", "name": "Misc", "confidence": 0.9},
            {"cluster": "c2", "name": "Unifolio Pricing", "confidence": 0.9}]})
        .to_string(),
        400,
        40,
    );
    provider.push_text(
        &json!({"folders": [
            {"cluster": "c1", "name": "Plane Riot", "confidence": 0.9},
            {"cluster": "c2", "name": "Pricing", "confidence": 0.3}]})
        .to_string(),
        500,
        40,
    );
    let ai = env.ai(&provider);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
    };
    let st = assign(&env, &deps, &json!({}));
    assert_eq!(provider.calls(), 2, "{st}");
    let seen = provider.seen();
    let first = seen[0].request.outgoing_text();
    assert!(first.contains("Name folders for groups of the user's conversations"));
    assert!(
        first.contains("cluster: c1")
            && first.contains("words: ")
            && first.contains("titles: riot-00")
    );
    // the conversations of a space no AI may read never travel
    assert!(
        !provider.seen_text().contains("halbmarathon")
            && !provider.seen_text().contains("running-0")
    );
    let repair = seen[1].request.outgoing_text();
    assert!(repair.contains("generic category name"), "{repair}");

    let w = env.db.writer();
    let riot = folders::get(
        &w,
        &folders::folder_of(&w, "conversation", &a[0])
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        (
            riot.name.as_str(),
            riot.created_by.as_str(),
            riot.entry_count
        ),
        ("Plane Riot", "ai", 7)
    );
    // not sure: the cluster stays unnamed in the Inbox, with what the model guessed
    assert_eq!(folders::folder_of(&w, "conversation", &b[0]).unwrap(), None);
    let cards = inbox::list(
        &w,
        &inbox::Filter {
            kind: Some(folders::INBOX_NAME),
            ..inbox::Filter::default()
        },
        env.now(),
    )
    .unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].payload["title"],
        "7 conversations look related. Name them?"
    );
    assert_eq!(cards[0].payload["suggested"], "Pricing");
    assert_eq!(
        cards[0].payload["conversations"].as_array().unwrap().len(),
        7
    );
    // the cluster the model never saw is named from its own words, under a run row without a model
    let run_c = folders::get(
        &w,
        &folders::folder_of(&w, "conversation", &c[0])
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(run_c.created_by, "rules");
    drop(w);
    assert_eq!(
        (st["folders_created"].as_u64(), st["unnamed"].as_u64()),
        (Some(2), Some(1)),
        "{st}"
    );
    let run = env.run(st["run_id"].as_str().unwrap());
    assert_eq!(
        (
            run["mode"].as_str(),
            run["model"].as_str(),
            run["prompt_version"].as_str()
        ),
        (Some("api"), Some("test-model"), Some("folder_names.v1"))
    );
    assert!(run["tokens_in"].as_i64().unwrap() >= 900 && run["cost_usd"].as_f64().unwrap() > 0.0);
    let fallback = env.run(st["no_ai_run_id"].as_str().unwrap());
    assert_eq!(
        (fallback["mode"].as_str(), fallback["model"].is_null()),
        (Some("no_ai"), true)
    );
    assert_eq!(run_c.run_id.as_deref(), st["no_ai_run_id"].as_str());
    // asked once: the next run does not write the card again, and does not call for the same cluster
    let again = assign(&env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(again["unnamed"].as_u64(), Some(0), "{again}");
}

#[test]
fn what_a_person_did_stays_and_a_merge_is_undone_exactly() {
    let env = bare();
    let (a, b, c) = three_topics(&env);
    let deps = Deps::no_ai(&Words);
    assign(&env, &deps, &json!({}));
    let (fa, fb, fc) = (
        folder_with(&env, &a[0]),
        folder_with(&env, &b[0]),
        folder_with(&env, &c[0]),
    );
    {
        let w = env.db.writer();
        // test 47, second half: a renamed folder keeps its name through a new clustering
        folders::rename(&w, &fa, "  Mein   Flugzeugspiel ", env.now()).unwrap();
        // the person files one pricing conversation with the game, and one on purpose nowhere
        folders::assign(&w, "conversation", &b[0], Some(&fa), env.now()).unwrap();
        folders::assign(&w, "conversation", &b[1], None, env.now()).unwrap();
        assert!(folders::rename(&w, &fa, " ", env.now()).is_err());
    }
    let st = assign(&env, &deps, &json!({"recluster": true}));
    assert_eq!(st["folders_dissolved"].as_u64(), Some(0), "{st}");
    {
        let w = env.db.writer();
        let f = folders::get(&w, &fa).unwrap();
        assert_eq!(
            (f.name.as_str(), f.human, f.renamed_by_user, f.entry_count),
            ("Mein Flugzeugspiel", true, true, 8)
        );
        assert_eq!(
            folders::folder_of(&w, "conversation", &b[0])
                .unwrap()
                .as_deref(),
            Some(fa.as_str())
        );
        assert_eq!(folders::folder_of(&w, "conversation", &b[1]).unwrap(), None);
        // the rest of the pricing folder is still the pricing folder
        assert_eq!(
            folders::folder_of(&w, "conversation", &b[2])
                .unwrap()
                .as_deref(),
            Some(fb.as_str())
        );
        assert_eq!(folders::get(&w, &fb).unwrap().entry_count, 5);
    }

    // test 48: merge + undo restores the state exactly; no membership row is copied or deleted
    let folders_before = env.objects("SELECT * FROM folders ORDER BY id", &[]);
    let members_before = env.objects("SELECT * FROM folder_membership ORDER BY object_id", &[]);
    let merged = {
        let w = env.db.writer();
        folders::merge(&w, &fb, &fc, "user", env.now()).unwrap()
    };
    // the folder with more entries stays
    assert_eq!(
        (merged.target.as_str(), merged.source.as_str()),
        (fc.as_str(), fb.as_str())
    );
    assert_eq!(
        env.objects("SELECT * FROM folder_membership ORDER BY object_id", &[]),
        members_before
    );
    {
        let w = env.db.writer();
        let listed = folders::list(&w).unwrap();
        assert_eq!(listed.len(), 2);
        let target = listed.iter().find(|f| f.id == fc).unwrap();
        assert_eq!((target.entry_count, target.human), (12, true));
        assert_eq!(folders::members(&w, &fc, 100, 0).unwrap().len(), 12);
        assert_eq!(
            folders::folder_of(&w, "conversation", &b[2])
                .unwrap()
                .as_deref(),
            Some(fc.as_str())
        );
        assert_eq!(folders::resolve(&w, &fb).unwrap(), fc);
        assert!(
            folders::merge(&w, &fb, &fc, "user", env.now()).is_err(),
            "already one folder"
        );
        assert_eq!(
            folders::last_merge(&w).unwrap().as_deref(),
            Some(merged.action_id.as_str())
        );
    }
    // a run treats both as one folder of the person and leaves them alone
    let st = assign(&env, &deps, &json!({"recluster": true}));
    assert_eq!(
        (
            st["folders_dissolved"].as_u64(),
            st["folders_created"].as_u64()
        ),
        (Some(0), Some(0)),
        "{st}"
    );
    assert_eq!(
        env.objects("SELECT * FROM folder_membership ORDER BY object_id", &[]),
        members_before
    );
    {
        let w = env.db.writer();
        assert_eq!(folders::undo(&w, &merged.action_id, env.now()).unwrap(), fb);
        assert!(folders::undo(&w, &merged.action_id, env.now()).is_err());
        assert_eq!(folders::last_merge(&w).unwrap(), None);
    }
    assert_eq!(
        env.objects("SELECT * FROM folders ORDER BY id", &[]),
        folders_before
    );
    assert_eq!(
        env.objects("SELECT * FROM folder_membership ORDER BY object_id", &[]),
        members_before
    );
    assert_eq!(env.num("SELECT count(*) FROM action_log WHERE command = 'merge_folders' AND undone_at IS NOT NULL", &[]), 1);

    // a folder of the person: made by hand, nested two levels at most, the one that stays in a merge
    let w = env.db.writer();
    let mine = folders::create(&w, "Kunden", None, None, env.now()).unwrap();
    let sub = folders::create(&w, "LOOMseven", Some(&mine), None, env.now()).unwrap();
    assert!(folders::create(&w, "Too deep", Some(&sub), None, env.now()).is_err());
    assert!(
        folders::move_to(&w, &mine, Some(&fc), None, env.now()).is_err(),
        "it has a folder inside"
    );
    folders::move_to(&w, &fb, Some(&mine), None, env.now()).unwrap();
    assert!(folders::get(&w, &fb).unwrap().human);
    let m = folders::merge(&w, &fc, &sub, "user", env.now()).unwrap();
    assert_eq!(
        m.target, sub,
        "the folder the person made stays, whatever the counts"
    );
}

#[test]
fn a_paused_job_stops_and_continues_later() {
    let env = bare();
    three_topics(&env);
    let deps = Deps::no_ai(&Words);
    let job = env.queue("assign_folders", &json!({}));
    {
        let w = env.db.writer();
        jobs::set_state(&w, &job, "pause").unwrap();
    }
    let st = run_assign_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(
        (st["stopped"].as_bool(), st["folders_created"].as_u64()),
        (Some(true), Some(0))
    );
    assert_eq!(env.run(st["run_id"].as_str().unwrap())["status"], "partial");
    assert_eq!(env.num("SELECT count(*) FROM folders", &[]), 0);
    {
        let w = env.db.writer();
        assert_eq!(jobs::get(&w, &job).unwrap().status, "paused");
        jobs::set_state(&w, &job, "resume").unwrap();
        assert_eq!(jobs::claim(&w, "test", env.now()).unwrap().unwrap().id, job);
    }
    let st = run_assign_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(
        (st["stopped"].as_bool(), st["folders_created"].as_u64()),
        (Some(false), Some(3)),
        "{st}"
    );
    let w = env.db.writer();
    let j = jobs::get(&w, &job).unwrap();
    assert_eq!(
        (j.status.as_str(), j.checkpoint["done"].as_u64()),
        ("done", Some(23))
    );
    let names: BTreeSet<String> = folders::list(&w)
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names.len(), 3);
}
