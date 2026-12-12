//! `memory_view`: what the Lessons view and the Inbox read, and the marks a person's decisions
//! leave (08 §5.4, §5.5; 05 §1.6, §9.3). The lessons come out of the two jobs in No-AI mode on a
//! temporary record; all conversations are invented.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::ids::new_id;
use cortex_core::lessons::{store, Deps};
use cortex_core::memory_view::{self as view, LessonEdit, LessonQuery};
use cortex_core::spaces_view::Opening;
use cortex_core::Error;
use lessons_common::*;
use rusqlite::params;
use serde_json::{json, Value};

const RENDER: &[Row] = &[
    ("user", "render mal die szene für das möbelhaus in 4k"),
    (
        "assistant",
        "Starte jetzt: blender -b drift.blend -a (4096 samples, ca. 3 h 40 min).",
    ),
    (
        "user",
        "STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac. ich hab das schon mal gesagt",
    ),
    ("assistant", "Verstanden, abgebrochen."),
];

const PUSH: &[Row] = &[
    ("user", "push the fix"),
    ("assistant", "Pushed with --force to origin/main."),
    (
        "user",
        "never do that again. always ask before you force push",
    ),
    ("assistant", "Understood."),
];

/// Two conversations, two lessons; returns (env, render lesson, push lesson, the two conversations).
fn two_lessons() -> (Env, String, String, [String; 2]) {
    let env = bare();
    let a = env.talk(
        "s-render",
        Some("/Users/lena/code/drift-film"),
        T0 - 3 * DAY,
        RENDER,
        true,
    );
    let b = env.talk(
        "s-push",
        Some("/Users/lena/code/atlas"),
        T0 - DAY,
        PUSH,
        false,
    );
    env.both(&Deps::no_ai(&Words));
    let rows = env.lesson_rows();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let id = |word: &str| {
        rows.iter()
            .find(|l| l["rule"].as_str().unwrap().to_lowercase().contains(word))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (render, push) = (id("render"), id("force push"));
    (env, render, push, [a, b])
}

fn q(f: impl FnOnce(&mut LessonQuery)) -> LessonQuery {
    let mut q = LessonQuery::default();
    f(&mut q);
    q
}

#[test]
fn list_filters_sort_and_counts() {
    let (env, render, push, _) = two_lessons();
    let w = env.db.writer();
    let now = env.now();
    let all = view::list_lessons(&w, &LessonQuery::default(), now).unwrap();
    assert_eq!(all.total, 2);
    assert_eq!(
        json!(all.counts),
        json!({"all": 2, "active": 2, "archived": 0, "new": 2, "violated_7d": 0})
    );
    // default sort: the rule said last comes first
    assert_eq!(all.lessons[0].id, push);
    let l = &all.lessons[1];
    assert_eq!(
        (l.id.as_str(), l.sources, l.times_corrected),
        (render.as_str(), 2, 1)
    );
    assert_eq!(l.clients, ["Claude Code"]);
    assert_eq!(
        l.project.as_ref().map(|p| p.name.as_str()),
        None,
        "a global rule"
    );
    assert!(!l.reviewed && !l.marks.confirmed && l.marks.fields.is_empty());
    assert!(all.projects.iter().any(|p| p.name == "drift-film"));

    let by_rule = view::list_lessons(&w, &q(|q| q.sort = Some("rule".into())), now).unwrap();
    assert_eq!(
        by_rule.lessons[0].id, push,
        "A to Z: \"Always ask …\" before \"Frag …\""
    );
    let z_to_a = view::list_lessons(
        &w,
        &q(|q| {
            q.sort = Some("rule".into());
            q.order = Some("desc".into());
        }),
        now,
    )
    .unwrap();
    assert_eq!(z_to_a.lessons[0].id, render);
    let found = view::list_lessons(&w, &q(|q| q.q = Some("force push".into())), now).unwrap();
    assert_eq!(
        (found.total, found.lessons[0].id.as_str()),
        (1, push.as_str())
    );
    let none = view::list_lessons(&w, &q(|q| q.q = Some("100%".into())), now).unwrap();
    assert_eq!(none.total, 0, "% is a character, not a wildcard");
    let high = view::list_lessons(&w, &q(|q| q.severity = Some("high".into())), now).unwrap();
    assert!(high.lessons.iter().all(|l| l.severity == "high"));
    assert_eq!(
        view::list_lessons(&w, &q(|q| q.status = Some("archived".into())), now)
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        view::list_lessons(&w, &q(|q| q.scope = Some("project".into())), now)
            .unwrap()
            .total,
        0
    );
    for bad in [
        q(|q| q.sort = Some("colour".into())),
        q(|q| q.status = Some("gone".into())),
        q(|q| q.severity = Some("huge".into())),
        q(|q| q.order = Some("up".into())),
        q(|q| q.violated_days = Some(0)),
    ] {
        assert!(matches!(
            view::list_lessons(&w, &bad, now),
            Err(Error::Invalid(_))
        ));
    }

    // "Violated in the last 7 days" reads the events (05 §9.5)
    w.execute(
        "INSERT INTO lesson_events(lesson_id, event, at) VALUES (?1, 'violated', ?2), (?3, 'violated', ?4)",
        params![render, now - DAY, push, now - 9 * DAY],
    )
    .unwrap();
    let broken = view::list_lessons(&w, &q(|q| q.violated_days = Some(7)), now).unwrap();
    assert_eq!(
        (broken.total, broken.lessons[0].id.as_str()),
        (1, render.as_str())
    );
    assert_eq!(broken.counts["violated_7d"], 1);
    let page = view::list_lessons(
        &w,
        &q(|q| {
            q.limit = Some(1);
            q.offset = Some(1);
        }),
        now,
    )
    .unwrap();
    assert_eq!(
        (page.total, page.lessons.len(), page.lessons[0].id.as_str()),
        (2, 1, render.as_str())
    );
}

#[test]
fn the_detail_quotes_the_words_exactly() {
    let (env, render, _, _) = two_lessons();
    let w = env.db.writer();
    let d = view::lesson_detail(&w, &render).unwrap();
    assert_eq!(d.row.id, render);
    assert!(d.mistake.starts_with("Starte jetzt"));
    assert_eq!(d.evidence.len(), 2);
    // the person's words first
    let mine = &d.evidence[0];
    assert!(mine.mine && mine.speaker == "user" && mine.role == "correction" && mine.verified);
    assert_eq!(
        mine.quote.as_deref(),
        Some("frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac.")
    );
    assert_eq!(mine.conversation.as_deref(), Some("s-render"));
    assert_eq!(mine.source, "Claude Code");
    assert_eq!(d.evidence[1].role, "mistake");
    // every quote is the stored range of the record, counted in characters
    for e in &d.evidence {
        let text: String = w
            .query_row(
                "SELECT text FROM records WHERE id = ?1",
                [&e.record_id],
                |r| r.get(0),
            )
            .unwrap();
        let (a, b) = (
            usize::try_from(e.quote_start.unwrap()).unwrap(),
            usize::try_from(e.quote_end.unwrap()).unwrap(),
        );
        let cut: String = text.chars().skip(a).take(b - a).collect();
        assert_eq!(e.quote.as_deref(), Some(cut.as_str()));
        assert!(e.short.starts_with("rec_"));
    }
    assert_eq!(d.history.len(), 1);
    assert_eq!(d.history[0].event, "created");
    // a record the person hid keeps its place and shows no words
    w.execute(
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE id = ?1",
        [&mine.record_id],
    )
    .unwrap();
    let d = view::lesson_detail(&w, &render).unwrap();
    assert_eq!(d.evidence[0].quote, None);
    assert!(matches!(
        view::lesson_detail(&w, "les_nope"),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn confirm_edit_archive_restore_leave_the_marks_of_a_person() {
    let (env, render, push, _) = two_lessons();
    let before = env.originals();
    let w = env.db.writer();
    let now = env.now();
    let overrides = |id: &str| -> Vec<Value> {
        let mut st = w
            .prepare("SELECT field, value FROM human_overrides WHERE object_type = 'lesson' AND object_id = ?1 ORDER BY field")
            .unwrap();
        let rows = st
            .query_map([id], |r| {
                Ok(json!([
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?
                ]))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    };
    let events = |id: &str| -> Vec<String> {
        let mut st = w
            .prepare("SELECT event || ':' || coalesce(client, '') FROM lesson_events WHERE lesson_id = ?1 ORDER BY id")
            .unwrap();
        let rows = st.query_map([id], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };

    // confirm: confidence 1, once
    view::confirm(&w, &render, now).unwrap();
    view::confirm(&w, &render, now + 1).unwrap();
    assert_eq!(overrides(&render), [json!(["confirmed", "1"])]);
    assert_eq!(events(&render), ["created:", "confirmed:app"]);
    let l = store::lesson(&w, &render).unwrap().unwrap();
    assert!((l.confidence - 1.0).abs() < 1e-9);
    assert!(store::human(&w, &render).unwrap().certain());
    // … and a recompute by a run keeps it
    store::recompute(&w, &render, now + 2).unwrap();
    assert!((store::lesson(&w, &render).unwrap().unwrap().confidence - 1.0).abs() < 1e-9);

    // edit: each changed field is marked, the edit is one line of history
    let prj: String = w
        .query_row("SELECT id FROM projects WHERE name = 'atlas'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let e = LessonEdit {
        rule: Some("  Ask before every force push.  ".into()),
        title: Some("Ask before force pushing".into()),
        severity: Some("low".into()),
        scope: Some("project".into()),
        project_id: Some(prj.clone()),
        never_when: Some("on a branch only I use".into()),
        ..LessonEdit::default()
    };
    let changed = view::edit(&w, &push, &e, &Words, now + 3, Opening::Confirmed).unwrap();
    assert_eq!(
        changed,
        ["rule", "title", "never_when", "severity", "scope"]
    );
    assert_eq!(
        overrides(&push),
        [
            json!(["never_when", "on a branch only I use"]),
            json!(["rule", "Ask before every force push."]),
            json!(["scope", format!("project:{prj}")]),
            json!(["severity", "low"]),
            json!(["title", "Ask before force pushing"]),
        ]
    );
    assert_eq!(events(&push), ["created:", "edited:app"]);
    let l = store::lesson(&w, &push).unwrap().unwrap();
    assert_eq!(
        (
            l.rule.as_str(),
            l.severity.as_str(),
            l.scope.as_str(),
            l.project_id.as_deref()
        ),
        (
            "Ask before every force push.",
            "low",
            "project",
            Some(prj.as_str())
        ),
        "only the person lowers a severity, and a recompute keeps it"
    );
    let h = store::human(&w, &push).unwrap();
    assert!(
        h.edited
            && h.locked("rule")
            && h.locked("severity")
            && h.locked("scope")
            && !h.locked("mistake")
    );
    // the meaning search finds the new words
    let chunk: String = w
        .query_row(
            "SELECT text FROM chunks WHERE owner_type = 'lesson' AND owner_id = ?1",
            [&push],
            |r| r.get(0),
        )
        .unwrap();
    assert!(chunk.starts_with("Ask before every force push."));
    // the same edit again changes nothing and leaves no second line
    assert_eq!(
        view::edit(&w, &push, &e, &Words, now + 4, Opening::Confirmed)
            .unwrap()
            .len(),
        0
    );
    assert_eq!(events(&push).len(), 2);
    // a second value replaces the first mark of that field
    let e2 = LessonEdit {
        severity: Some("high".into()),
        scope: Some("global".into()),
        ..LessonEdit::default()
    };
    assert_eq!(
        view::edit(&w, &push, &e2, &Words, now + 5, Opening::Confirmed).unwrap(),
        ["severity", "scope"]
    );
    assert!(overrides(&push).contains(&json!(["severity", "high"])));
    assert!(overrides(&push).contains(&json!(["scope", "global"])));
    assert_eq!(overrides(&push).len(), 5);
    for bad in [
        LessonEdit {
            rule: Some(" ".into()),
            ..LessonEdit::default()
        },
        LessonEdit {
            rule: Some("x".repeat(161)),
            ..LessonEdit::default()
        },
        LessonEdit {
            severity: Some("huge".into()),
            ..LessonEdit::default()
        },
        LessonEdit {
            scope: Some("space".into()),
            ..LessonEdit::default()
        },
        LessonEdit {
            scope: Some("planet".into()),
            ..LessonEdit::default()
        },
    ] {
        assert!(matches!(
            view::edit(&w, &push, &bad, &Words, now + 6, Opening::Confirmed),
            Err(Error::Invalid(_))
        ));
    }
    assert!(matches!(
        view::edit(&w, "les_nope", &e2, &Words, now, Opening::Confirmed),
        Err(Error::NotFound(_))
    ));

    // archive and restore
    assert!(view::archive(&w, &push, &Words, now + 7).unwrap());
    assert!(!view::archive(&w, &push, &Words, now + 8).unwrap());
    let h = store::human(&w, &push).unwrap();
    assert!(h.archived && h.touched());
    assert_eq!(
        store::lesson(&w, &push).unwrap().unwrap().status,
        "archived"
    );
    let chunks: i64 = w
        .query_row(
            "SELECT count(*) FROM chunks WHERE owner_type = 'lesson' AND owner_id = ?1",
            [&push],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(chunks, 0, "an archived rule is not found by meaning");
    assert!(view::restore(&w, &push, &Words, now + 9).unwrap());
    assert!(!view::restore(&w, &push, &Words, now + 10).unwrap());
    let h = store::human(&w, &push).unwrap();
    assert!(
        !h.archived && h.touched(),
        "still decided by a person: no run archives it"
    );
    assert_eq!(
        events(&push),
        [
            "created:",
            "edited:app",
            "edited:app",
            "archived:app",
            "restored:app"
        ]
    );
    let list = view::list_lessons(&w, &LessonQuery::default(), now + 11).unwrap();
    assert_eq!(list.counts["new"], 0, "both were looked at");
    // a lesson merged into another stays where it is
    w.execute(
        "UPDATE lessons SET status = 'archived', merged_into = ?2 WHERE id = ?1",
        params![push, render],
    )
    .unwrap();
    assert!(matches!(
        view::restore(&w, &push, &Words, now + 12),
        Err(Error::Invalid(_))
    ));
    drop(w);
    assert_eq!(env.originals(), before, "no record changed");
    env.verify_ok();
}

fn space(env: &Env, name: &str) -> String {
    let id = new_id("spc");
    env.db
        .writer()
        .execute(
            "INSERT INTO spaces(id, name, slug, color, ai_access, sealed, created_by, created_at) \
             VALUES (?1, ?2, lower(?2), '#AABBCC', 'all', 0, 'test', ?3)",
            params![id, name, T0],
        )
        .unwrap();
    id
}

fn card(env: &Env, kind: &str, object_type: &str, object_id: &str, payload: &Value) -> String {
    let id = new_id("inb");
    env.db
        .writer()
        .execute(
            "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                kind,
                object_type,
                object_id,
                payload.to_string(),
                env.now()
            ],
        )
        .unwrap();
    id
}

#[test]
fn inbox_where_does_this_go_and_back() {
    let (env, _, _, [conv, _]) = two_lessons();
    let business = space(&env, "Business");
    let writing = space(&env, "Writing");
    let first: String = env
        .db
        .writer()
        .query_row(
            "SELECT id FROM records WHERE conversation_id = ?1 ORDER BY num LIMIT 1",
            [&conv],
            |r| r.get(0),
        )
        .unwrap();
    // a machine guess below the bar, as the classification step leaves it
    env.db
        .writer()
        .execute(
            "INSERT INTO record_annotations(record_id, field, value, confidence, created_by, created_at, is_current) \
             SELECT id, 'space', ?2, 0.54, 'rules', ?3, 1 FROM records WHERE conversation_id = ?1",
            params![conv, business, T0],
        )
        .unwrap();
    let id = card(
        &env,
        "space_unsure",
        "conversation",
        &conv,
        &json!({"question": "Is this Business?", "field": "space", "value": business, "name": "Business",
                "conversation_id": conv, "record_id": first, "records": 4, "mean_conf": 0.54}),
    );
    let w = env.db.writer();
    let now = env.now();
    let inbox = view::list_inbox(&w, None, now).unwrap();
    assert_eq!(
        json!(inbox.counts),
        json!({"done": 0, "lessons": 0, "open": 1, "other": 0, "spaces": 1})
    );
    let item = &inbox.items[0];
    assert_eq!(
        (item.head.as_str(), item.title.as_str(), item.group),
        ("WHERE DOES THIS GO?", "Is this Business?", "spaces")
    );
    assert_eq!(
        json!(item.actions),
        json!([{"id": "accept", "label": "Business", "needs": null},
               {"id": "other", "label": "Other space", "needs": "space"},
               {"id": "unsorted", "label": "Leave unsorted", "needs": null}])
    );
    assert_eq!(
        item.body["suggestion"],
        json!({"id": business, "name": "Business", "sure": 0.54})
    );
    assert!(item.body["record"]["excerpt"]
        .as_str()
        .unwrap()
        .starts_with("render mal"));
    assert_eq!(inbox.spaces.len(), 2);

    let placed = |w: &rusqlite::Connection| -> Value {
        let (spaces, space_conf): (String, Option<f64>) = w
            .query_row(
                "SELECT group_concat(DISTINCT coalesce(space_id, '-')), max(space_conf) FROM records WHERE conversation_id = ?1",
                [&conv],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let conv_space: Option<String> = w
            .query_row(
                "SELECT space_id FROM conversations WHERE id = ?1",
                [&conv],
                |r| r.get(0),
            )
            .unwrap();
        let by_user: i64 = w
            .query_row(
                "SELECT count(*) FROM record_annotations a JOIN records r ON r.id = a.record_id \
                  WHERE r.conversation_id = ?1 AND a.field = 'space' AND a.is_current = 1 AND a.created_by = 'user'",
                [&conv],
                |r| r.get(0),
            )
            .unwrap();
        let current: i64 = w
            .query_row(
                "SELECT count(*) FROM record_annotations a JOIN records r ON r.id = a.record_id \
                  WHERE r.conversation_id = ?1 AND a.field = 'space' AND a.is_current = 1",
                [&conv],
                |r| r.get(0),
            )
            .unwrap();
        let marks: i64 = w
            .query_row(
                "SELECT count(*) FROM human_overrides WHERE object_type = 'conversation' AND object_id = ?1 AND field = 'space'",
                [&conv],
                |r| r.get(0),
            )
            .unwrap();
        json!([spaces, space_conf, conv_space, by_user, current, marks])
    };
    assert_eq!(placed(&w), json!(["-", null, null, 0, 4, 0]));

    // "Other space" needs one, and one that exists
    assert!(matches!(
        view::resolve(&w, &id, "other", None, &Words, now, Opening::Confirmed),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        view::resolve(
            &w,
            &id,
            "other",
            Some("spc_nope"),
            &Words,
            now,
            Opening::Confirmed
        ),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        view::resolve(&w, &id, "explode", None, &Words, now, Opening::Confirmed),
        Err(Error::Invalid(_))
    ));

    let done = view::resolve(&w, &id, "accept", None, &Words, now, Opening::Confirmed).unwrap();
    assert_eq!(done.status, "resolved");
    assert_eq!(
        done.resolution,
        Some(json!({"action": "accept", "label": "Business", "value": null, "by": "app"}))
    );
    assert_eq!(placed(&w), json!([business, 1.0, business, 4, 4, 1]));
    assert_eq!(view::list_inbox(&w, None, now).unwrap().items.len(), 0);
    assert_eq!(
        view::list_inbox(&w, Some("done"), now).unwrap().items.len(),
        1
    );
    assert!(matches!(
        view::resolve(&w, &id, "accept", None, &Words, now, Opening::Confirmed),
        Err(Error::Invalid(_))
    ));

    // undo: everything is where it was, the machine's guess counts again
    let open = view::undo(&w, &id, &Words, now + 1, Opening::Confirmed).unwrap();
    assert_eq!(
        (open.status.as_str(), open.resolution.clone()),
        ("open", None)
    );
    assert_eq!(placed(&w), json!(["-", null, null, 0, 4, 0]));
    assert!(matches!(
        view::undo(&w, &id, &Words, now + 2, Opening::Confirmed),
        Err(Error::Invalid(_))
    ));

    let done = view::resolve(
        &w,
        &id,
        "other",
        Some(&writing),
        &Words,
        now + 3,
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(done.resolution.as_ref().unwrap()["label"], "Writing");
    assert_eq!(placed(&w), json!([writing, 1.0, writing, 4, 4, 1]));
    view::undo(&w, &id, &Words, now + 4, Opening::Confirmed).unwrap();
    view::resolve(
        &w,
        &id,
        "unsorted",
        None,
        &Words,
        now + 5,
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(
        placed(&w),
        json!(["-", null, null, 4, 4, 1]),
        "unsorted by the person's word"
    );
    view::undo(&w, &id, &Words, now + 6, Opening::Confirmed).unwrap();
    assert_eq!(placed(&w), json!(["-", null, null, 0, 4, 0]));

    // dismissed cards are done and can come back
    let gone = view::dismiss(&w, &id, now + 7).unwrap();
    assert_eq!(gone.status, "dismissed");
    assert_eq!(
        view::list_inbox(&w, Some("all"), now).unwrap().counts["done"],
        1
    );
    assert_eq!(
        view::undo(&w, &id, &Words, now + 8, Opening::Confirmed)
            .unwrap()
            .status,
        "open"
    );
    assert!(matches!(
        view::dismiss(&w, "inb_nope", now),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        view::list_inbox(&w, Some("soon"), now),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn inbox_cards_about_lessons() {
    let (env, render, push, _) = two_lessons();
    let now = env.now();
    let w = env.db.writer();
    // "These two rules disagree": the newer rule is offered first
    assert!(store::conflict(&w, &render, &push, now).unwrap());
    let inbox = view::list_inbox(&w, None, now).unwrap();
    let c = inbox.items[0].clone();
    assert_eq!(
        (c.head.as_str(), c.group),
        ("THESE TWO RULES DISAGREE", "lessons")
    );
    assert_eq!(c.body["new"]["id"], json!(push));
    assert_eq!(c.body["old"]["id"], json!(render));
    assert_eq!(
        c.body["old"]["quote"],
        "frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac."
    );
    assert_eq!(
        c.actions.iter().map(|a| a.id).collect::<Vec<_>>(),
        ["keep_new", "keep_old", "both"]
    );
    assert_eq!(
        view::lesson_detail(&w, &push).unwrap().inbox,
        std::slice::from_ref(&c.id)
    );

    view::resolve(
        &w,
        &c.id,
        "keep_new",
        None,
        &Words,
        now + 1,
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(
        store::lesson(&w, &render).unwrap().unwrap().status,
        "archived"
    );
    assert!(store::human(&w, &render).unwrap().archived);
    assert_eq!(store::lesson(&w, &push).unwrap().unwrap().status, "active");
    view::undo(&w, &c.id, &Words, now + 2, Opening::Confirmed).unwrap();
    assert_eq!(
        store::lesson(&w, &render).unwrap().unwrap().status,
        "active"
    );
    let h = store::human(&w, &render).unwrap();
    assert!(
        !h.archived && h.fields.is_empty(),
        "the mark went with the answer"
    );
    view::resolve(
        &w,
        &c.id,
        "keep_old",
        None,
        &Words,
        now + 3,
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(
        store::lesson(&w, &push).unwrap().unwrap().status,
        "archived"
    );
    view::undo(&w, &c.id, &Words, now + 4, Opening::Confirmed).unwrap();
    let both = view::resolve(&w, &c.id, "both", None, &Words, now + 5, Opening::Confirmed).unwrap();
    assert_eq!(both.resolution.as_ref().unwrap()["label"], "Both are true");
    assert_eq!(
        (
            store::lesson(&w, &render).unwrap().unwrap().status,
            store::lesson(&w, &push).unwrap().unwrap().status
        ),
        ("active".to_string(), "active".to_string())
    );

    // "Suggested wording update": the person's rule stays until they take the new one
    let old = store::lesson(&w, &push).unwrap().unwrap().rule;
    let u = store::inbox(
        &w,
        store::INBOX_WORDING,
        &push,
        &json!({"title": "Suggested wording update", "suggested": {"rule": "Always ask before a force push."}}),
        now + 6,
    )
    .unwrap();
    let item = view::inbox_item(&w, &u).unwrap();
    assert_eq!(item.head, "SUGGESTED WORDING UPDATE");
    assert_eq!(item.body["current"], json!({"rule": old}));
    assert_eq!(
        item.body["suggested"],
        json!({"rule": "Always ask before a force push."})
    );
    view::resolve(&w, &u, "apply", None, &Words, now + 7, Opening::Confirmed).unwrap();
    assert_eq!(
        store::lesson(&w, &push).unwrap().unwrap().rule,
        "Always ask before a force push."
    );
    assert!(store::human(&w, &push).unwrap().locked("rule"));
    view::undo(&w, &u, &Words, now + 8, Opening::Confirmed).unwrap();
    assert_eq!(store::lesson(&w, &push).unwrap().unwrap().rule, old);
    view::resolve(&w, &u, "keep", None, &Words, now + 9, Opening::Confirmed).unwrap();
    assert_eq!(store::lesson(&w, &push).unwrap().unwrap().rule, old);

    // "A rule you archived was corrected again"
    view::archive(&w, &render, &Words, now + 10).unwrap();
    let record: String = w
        .query_row(
            "SELECT id FROM records WHERE text LIKE 'STOPP.%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let a = store::inbox(
        &w,
        store::INBOX_ARCHIVED,
        &render,
        &json!({"title": "A rule you archived was corrected again", "record": record}),
        now + 11,
    )
    .unwrap();
    let item = view::inbox_item(&w, &a).unwrap();
    assert!(item.body["record"]["excerpt"]
        .as_str()
        .unwrap()
        .starts_with("STOPP."));
    view::resolve(
        &w,
        &a,
        "restore",
        None,
        &Words,
        now + 12,
        Opening::Confirmed,
    )
    .unwrap();
    assert_eq!(
        store::lesson(&w, &render).unwrap().unwrap().status,
        "active"
    );
    view::undo(&w, &a, &Words, now + 13, Opening::Confirmed).unwrap();
    assert_eq!(
        store::lesson(&w, &render).unwrap().unwrap().status,
        "archived"
    );
    view::resolve(&w, &a, "keep", None, &Words, now + 14, Opening::Confirmed).unwrap();
    assert_eq!(
        store::lesson(&w, &render).unwrap().unwrap().status,
        "archived"
    );

    // a kind this view does not know yet shows its question and can only be dismissed
    drop(w);
    let x = card(
        &env,
        "outcome_check",
        "note",
        "nte_x",
        &json!({"question": "Did the launch work?", "statement": "Launch the site on Friday.", "record": record}),
    );
    let w = env.db.writer();
    let item = view::inbox_item(&w, &x).unwrap();
    assert_eq!(
        (item.head.as_str(), item.title.as_str(), item.group),
        ("OUTCOME CHECK", "Did the launch work?", "other")
    );
    assert_eq!(item.actions.len(), 0);
    assert_eq!(item.body["statement"], "Launch the site on Friday.");
    assert!(item.body["record"]["excerpt"]
        .as_str()
        .unwrap()
        .starts_with("STOPP."));
    assert!(matches!(
        view::resolve(&w, &x, "accept", None, &Words, now, Opening::Confirmed),
        Err(Error::Invalid(_))
    ));
    assert_eq!(view::dismiss(&w, &x, now + 15).unwrap().status, "dismissed");
    let counts = view::list_inbox(&w, None, now + 16).unwrap().counts;
    assert_eq!(
        json!(counts),
        json!({"done": 4, "lessons": 0, "open": 0, "other": 0, "spaces": 0})
    );
}
