//! 05 §2 and §3: the three modes, the send gate, the budget guard, the cost estimate, the cache and the
//! retry ladder — through the call wrapper, with a scripted provider. Nothing here touches a network;
//! every refusal test also proves that the provider was not called.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use cortex_core::clock::{Clock as _, TestClock};
use cortex_core::db::{set_setting, Db};
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Tokens;
use cortex_core::ingest::run;
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::llm::budget::{self, Account, Billing, BudgetRefusal, BudgetState, UsageRow};
use cortex_core::llm::call::{FallbackKind, Jitter, Mixing, Sleeper};
use cortex_core::llm::estimate::{self, Reason, Speed, StepInput};
use cortex_core::llm::payload::{SourceRecord, Withheld};
use cortex_core::llm::pricing::Price;
use cortex_core::llm::provider::{Caps, Role, Stop};
use cortex_core::llm::{
    cache, AiAccess, CallSpec, FakeProvider, Llm, LlmResponse, Mode, Outcome, ProviderError,
    Refusal, Route, Usage,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;

/// One token per word: sums can be checked by hand.
struct Words;
impl Tokens for Words {
    fn count(&self, text: &str) -> usize {
        text.split_whitespace().count()
    }
}

#[derive(Default)]
struct Naps(Mutex<Vec<u64>>);
impl Sleeper for Naps {
    fn sleep_ms(&self, ms: u64) {
        self.0.lock().unwrap().push(ms);
    }
}

struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

fn ms(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// Tuesday 10 November 2026, noon UTC: 21 days of the month left, today included.
fn noon() -> i64 {
    ms("2026-11-10T12:00:00Z")
}

struct World {
    dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
    naps: Naps,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
        Self {
            dir,
            db,
            clock: TestClock::new(noon(), 0),
            naps: Naps::default(),
        }
    }

    fn llm<'a>(&'a self, conn: &'a Connection) -> Llm<'a> {
        Llm {
            conn,
            clock: &self.clock,
            tok: &Words,
            sleeper: &self.naps,
            jitter: &Half,
            tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
        }
    }
}

fn set_mode(conn: &Connection, mode: &str) {
    set_setting(conn, "memory.mode", &json!(mode), noon()).unwrap();
}

/// $10 per million in, $50 per million out.
fn cheap() -> Price {
    Price::per_million(10.0, 50.0, None, None)
}

fn remote() -> FakeProvider {
    FakeProvider::remote("anthropic", "test-model").with_price(cheap())
}

fn account(conn: &Connection, provider: &str, cap: Option<f64>) -> Account {
    Account::create(conn, provider, Billing::Metered, cap, noon()).unwrap()
}

fn spend(conn: &Connection, account: &Account, step: &str, cost_usd: f64, at_ms: i64) {
    budget::record(
        conn,
        &UsageRow {
            account_id: &account.id,
            run_id: None,
            job_id: None,
            step,
            model: "test-model",
            usage: Usage::default(),
            batch_api: false,
            cost_usd,
            duration_ms: 0,
            at_ms,
        },
    )
    .unwrap();
}

fn usage_rows(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM ai_usage", [], |r| r.get(0))
        .unwrap()
}

fn schema() -> Value {
    json!({
        "type": "object", "required": ["items"], "additionalProperties": false,
        "properties": {"items": {"type": "array", "items": {
            "type": "object", "required": ["r", "label"], "additionalProperties": false,
            "properties": {
                "r": {"type": "string", "pattern": "^r[0-9]+$"},
                "label": {"type": "string"},
                "confidence": {"type": "number", "minimum": 0, "maximum": 1},
                "quote": {"type": "string", "maxLength": 200}
            }}}}
    })
}

fn user(id: &str, text: &str) -> SourceRecord {
    SourceRecord::derived(id, "user", text, AiAccess::All)
}

fn answer(handles: &[&str]) -> String {
    let items: Vec<Value> = handles
        .iter()
        .map(|h| json!({"r": h, "label": "idea"}))
        .collect();
    json!({ "items": items }).to_string()
}

fn spec<'a>(schema: &'a Value, records: &'a [SourceRecord]) -> CallSpec<'a> {
    CallSpec::new(
        "classify",
        "classify.v2",
        "classify.v2",
        "Label every record.",
        schema,
        records,
    )
}

fn route(p: &FakeProvider) -> Route<'_> {
    Route {
        provider: p,
        escalate: None,
        local_available: true,
    }
}

// ---------------------------------------------------------------------------------------- the gates

#[test]
fn gate_1_mode_no_ai_refuses_and_nothing_is_sent() {
    let w = World::new();
    let conn = w.db.writer();
    account(&conn, "anthropic", Some(100.0));
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let fake = remote();
    fake.push_text(&answer(&["r1"]), 100, 10);

    // nothing chosen yet: the mode is no_ai
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::ModeNoAi));
    set_mode(&conn, "no_ai");
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::ModeNoAi));
    // the global mode is api, but this step is switched off
    set_mode(&conn, "api");
    set_setting(
        &conn,
        "memory.step_models",
        &json!({"classify": {"mode": "no_ai"}}),
        noon(),
    )
    .unwrap();
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::ModeNoAi));

    assert_eq!(fake.calls(), 0);
    assert_eq!(usage_rows(&conn), 0);
}

#[test]
fn gate_1_local_mode_never_uses_a_remote_provider() {
    let w = World::new();
    let conn = w.db.writer();
    account(&conn, "anthropic", Some(100.0));
    Account::create(&conn, "ollama", Billing::FreeLocal, None, noon()).unwrap();
    set_mode(&conn, "local");
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];

    let far = remote();
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&far))
        .unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::ModeLocalOnly));
    assert_eq!(far.calls(), 0);

    let near = FakeProvider::local("ollama", "llama3.1:8b");
    near.push_text(&answer(&["r1"]), 100, 10);
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&near))
        .unwrap();
    let res = out.answered().unwrap();
    assert_eq!(res.parts.len(), 1);
    assert_eq!((near.calls(), res.cost), (1, 0.0));
}

#[test]
fn gate_2_space_cap_nothing_remote_unless_the_space_says_all() {
    let w = World::new();
    let conn = w.db.writer();
    account(&conn, "anthropic", Some(100.0));
    Account::create(&conn, "ollama", Billing::FreeLocal, None, noon()).unwrap();
    set_mode(&conn, "api");
    let schema = schema();
    let open = user("rec_open", "an idea about canvas export");
    let mut medical = user("rec_medical", "blood pressure was high today");
    medical.access = AiAccess::LocalOnly;
    let mut private = user("rec_private", "nobody reads this");
    private.access = AiAccess::None;
    let fake = remote();

    // a unit that spans spaces runs in the strictest mode of all of them
    let table: [(&[SourceRecord], bool, Mode); 5] = [
        (&[open.clone(), medical.clone()], true, Mode::Local),
        (&[open.clone(), medical.clone()], false, Mode::NoAi),
        (&[medical.clone()], true, Mode::Local),
        (&[open.clone(), private.clone()], true, Mode::NoAi),
        (&[private.clone()], true, Mode::NoAi),
    ];
    for (records, local_available, allowed) in table {
        let r = Route {
            provider: &fake,
            escalate: None,
            local_available,
        };
        let out = w.llm(&conn).call(&spec(&schema, records), &r).unwrap();
        assert_eq!(out, Outcome::Refused(Refusal::SpaceCap { allowed }));
    }
    assert_eq!(fake.calls(), 0);

    // a local model may read local_only, never none
    let near = FakeProvider::local("ollama", "llama3.1:8b");
    near.push_text(&answer(&["r1", "r2"]), 100, 10);
    let both = [open.clone(), medical.clone()];
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &both), &route(&near))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(res.parts.len(), 1);
    let with_private = [open.clone(), private.clone()];
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &with_private), &route(&near))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::SpaceCap {
            allowed: Mode::NoAi
        })
    );
    assert_eq!(near.calls(), 1);

    // a batch of unrelated records: the ones that may not go are taken out and reported
    let mixed = [open.clone(), medical.clone(), private.clone()];
    let mut s = spec(&schema, &mixed);
    s.mixing = Mixing::Filter;
    fake.push_text(&answer(&["r1"]), 100, 10);
    let res = w
        .llm(&conn)
        .call(&s, &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(fake.calls(), 1);
    let sent = fake.seen_text();
    assert!(sent.contains("canvas export"));
    assert!(!sent.contains("blood pressure") && !sent.contains("nobody reads this"));
    assert_eq!(
        res.withheld,
        [
            ("rec_medical".to_string(), Withheld::SpaceAccess),
            ("rec_private".to_string(), Withheld::SpaceAccess)
        ]
    );
    // and a batch with nothing that may go is refused
    let closed = [medical, private];
    let mut s = spec(&schema, &closed);
    s.mixing = Mixing::Filter;
    let out = w.llm(&conn).call(&s, &route(&fake)).unwrap();
    assert!(matches!(out, Outcome::Refused(Refusal::SpaceCap { .. })));
    assert_eq!(fake.calls(), 1);
}

const KEY: &str = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWx0123";

#[test]
fn gate_3_a_secret_in_a_record_is_redacted_before_it_leaves() {
    let w = World::new();
    let conn = w.db.writer();
    account(&conn, "anthropic", Some(100.0));
    set_mode(&conn, "api");
    let schema = schema();
    let records = [user(
        "rec_A",
        &format!("deploy with {KEY} and then tell me"),
    )];
    let fake = remote();
    fake.push_text(&answer(&["r1"]), 100, 10);
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!((fake.calls(), res.redactions), (1, 1));
    let sent = fake.seen_text();
    assert!(!sent.contains(KEY) && !sent.contains("AbCdEfGh"));
    assert!(sent.contains("deploy with \u{2039}secret:api_key\u{203a} and then tell me"));
}

#[test]
fn gate_3_a_secret_in_the_outgoing_text_stops_the_call() {
    let w = World::new();
    let conn = w.db.writer();
    account(&conn, "anthropic", Some(100.0));
    set_mode(&conn, "api");
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let fake = remote();

    // in the task line
    let task = format!("Return JSON matching the schema. Use {KEY}.");
    let mut s = spec(&schema, &records);
    s.task = &task;
    let out = w.llm(&conn).call(&s, &route(&fake)).unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::SecondCheck { part: "task" }));

    // in the step's system prompt
    let system = format!("Label every record. The key is {KEY}.");
    let mut s = spec(&schema, &records);
    s.system = &system;
    let out = w.llm(&conn).call(&s, &route(&fake)).unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::SecondCheck { part: "system" })
    );

    assert_eq!(fake.calls(), 0);
    assert_eq!(usage_rows(&conn), 0);
    // the stop is logged, without content
    let (n, bytes): (i64, i64) = conn
        .query_row(
            "SELECT count(*), coalesce(sum(bytes), 0) FROM egress_log WHERE outcome = 'blocked' AND route = 'ai'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((n, bytes), (2, 0));
}

#[test]
fn gate_4_the_owner_has_to_choose_the_provider() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    // an account exists, but for another provider
    account(&conn, "openai", Some(100.0));
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let fake = remote();
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::ProviderNotChosen {
            provider: "anthropic".into()
        })
    );
    assert_eq!(
        out.refusal().unwrap().to_string(),
        "No account is set up for anthropic"
    );
    assert_eq!(fake.calls(), 0);
}

#[test]
fn gate_5_budget_no_limit_no_price_no_call() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];

    // a metered account without a monthly limit sends nothing
    let acc = account(&conn, "anthropic", None);
    let fake = remote();
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::NoMonthlyCap))
    );
    assert_eq!(
        out.refusal().unwrap().to_string(),
        "Set a monthly limit to start"
    );

    // with a limit but without a price for the model the cost cannot be bounded
    conn.execute(
        "UPDATE ai_accounts SET monthly_cap = 50 WHERE id = ?1",
        [&acc.id],
    )
    .unwrap();
    let unpriced = FakeProvider::remote("anthropic", "unlisted-model");
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&unpriced))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::NoPrice))
    );

    // a paused account
    Account::pause(&conn, &acc.id, Some(noon() + 60_000)).unwrap();
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::AccountPaused {
            until_ms: noon() + 60_000
        }))
    );
    assert_eq!(
        (fake.calls(), unpriced.calls(), usage_rows(&conn)),
        (0, 0, 0)
    );
}

#[test]
fn gate_5_budget_exhaustion_blocks() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let acc = account(&conn, "anthropic", Some(100.0));
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let fake = remote();
    let call = |step: &'static str| {
        let s = CallSpec::new(step, "p.v1", "s.v1", "Do the step.", &schema, &records);
        w.llm(&conn).call(&s, &route(&fake)).unwrap()
    };
    let earlier = noon() - 5 * 86_400_000;

    // 85 of 100 spent: state warn, only priorities up to 4 run
    spend(&conn, &acc, "extract_conv", 85.0, earlier);
    let v = budget::view(&conn, &acc, noon(), &w.llm(&conn).tz)
        .unwrap()
        .unwrap();
    assert_eq!(v.state, BudgetState::Warn);
    assert_eq!(
        call("write_notes"),
        Outcome::Refused(Refusal::Budget(BudgetRefusal::WarnPriority))
    );
    assert_eq!(fake.calls(), 0);
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(call("detect_lessons").answered().is_some());
    assert_eq!(fake.calls(), 1);

    // the pipeline's 90 are used: the pipeline stops, Ask goes on from the reserve
    spend(&conn, &acc, "extract_conv", 5.0, earlier);
    // (another step than before: the answer of detect_lessons is in the cache and would cost nothing)
    assert_eq!(
        call("extract_conv"),
        Outcome::Refused(Refusal::Budget(BudgetRefusal::PipelinePaused))
    );
    assert_eq!(fake.calls(), 1);
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(call("ask").answered().is_some());
    assert_eq!(fake.calls(), 2);

    // the whole limit is used: nothing runs until the first of the month (local time)
    spend(&conn, &acc, "ask", 10.0, earlier);
    let resets_at_ms = ms("2026-11-30T23:00:00Z");
    for step in ["chat", "merge_lessons", "classify"] {
        assert_eq!(
            call(step),
            Outcome::Refused(Refusal::Budget(BudgetRefusal::Paused { resets_at_ms }))
        );
    }
    assert_eq!(fake.calls(), 2);
    // two answered calls, three rows written by hand
    assert_eq!(usage_rows(&conn), 5);

    // a new month starts from zero
    w.clock.set(ms("2026-12-01T08:00:00Z"));
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(call("classify").answered().is_some());
    assert_eq!(fake.calls(), 3);
}

#[test]
fn gate_5_budget_never_overrun_by_one_call_and_daily_pacing() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];

    // $1 000 per million in, $5 000 per million out: classify may answer with 1 800 tokens = $9
    let pricey = FakeProvider::remote("anthropic", "big-model")
        .with_price(Price::per_million(1_000.0, 5_000.0, None, None));
    let acc = account(&conn, "anthropic", Some(10.0));
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&pricey))
        .unwrap();
    let Outcome::Refused(Refusal::Budget(BudgetRefusal::WouldExceed {
        call_max,
        remaining,
    })) = out
    else {
        panic!("expected a refusal, got {out:?}");
    };
    // limit 10, reserve for Ask 1: 9 are left for the pipeline; the call can cost 9 plus its input
    assert!((remaining - 9.0).abs() < 1e-9);
    assert!(call_max > 9.0 && call_max < 9.5, "{call_max}");
    assert_eq!((pricey.calls(), usage_rows(&conn)), (0, 0));

    // pacing: limit 30, 6 spent today. daily_allow = (27 - 6) / 21 days * 1.5 = 1.5 < 6
    conn.execute(
        "UPDATE ai_accounts SET monthly_cap = 30 WHERE id = ?1",
        [&acc.id],
    )
    .unwrap();
    let acc = Account::load(&conn, &acc.id).unwrap();
    spend(&conn, &acc, "extract_conv", 6.0, noon() - 3_600_000);
    let v = budget::view(&conn, &acc, noon(), &w.llm(&conn).tz)
        .unwrap()
        .unwrap();
    assert_eq!((v.state, v.days_left), (BudgetState::Paced, 21));
    assert!((v.daily_allow - 1.5).abs() < 1e-9 && (v.pipeline_cap - 27.0).abs() < 1e-9);
    assert!((v.reserved_ask - 3.0).abs() < 1e-9 && (v.used - 0.2).abs() < 1e-9);
    // forecast: 6 spent in 10 days of 30
    assert!((v.forecast - 18.0).abs() < 1e-9);
    let fake = remote();
    let notes = CallSpec::new("write_notes", "p.v1", "s.v1", "Write.", &schema, &records);
    let out = w.llm(&conn).call(&notes, &route(&fake)).unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::Budget(BudgetRefusal::Paced)));
    assert_eq!(fake.calls(), 0);
    // classification (priority 3) is not paced
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .is_some());
    assert_eq!(
        budget::top_steps(&conn, &acc.id, noon(), &w.llm(&conn).tz, 5).unwrap()[0].0,
        "extract_conv"
    );
}

#[test]
#[allow(clippy::too_many_lines, reason = "one scenario, step by step")]
fn subscription_window_and_local_minutes() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];

    // subscription: no capacity set, nothing is sent
    let sub = Account::create(&conn, "claude_cli", Billing::Quota, None, noon()).unwrap();
    let cli = FakeProvider::remote("claude_cli", "subscription");
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&cli))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::QuotaUnknown))
    );
    // capacity 100 000 tokens per 5 h window, CORTEX may use 30 %
    conn.execute(
        "UPDATE ai_accounts SET quota_tokens = 100000 WHERE id = ?1",
        [&sub.id],
    )
    .unwrap();
    cli.push_text(&answer(&["r1"]), 20_000, 5_000);
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&cli))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!((res.cost, cli.calls()), (0.0, 1));
    // 25 000 used; the next call could use its input plus 1 800 out: still under 30 000
    cli.push_text(&answer(&["r1"]), 3_000, 500);
    let other = [user("rec_B", "another idea")];
    assert!(w
        .llm(&conn)
        .call(&spec(&schema, &other), &route(&cli))
        .unwrap()
        .answered()
        .is_some());
    // 28 500 used: one more does not fit
    let third = [user("rec_C", "a third idea")];
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &third), &route(&cli))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::QuotaWindow {
            used: 28_500,
            limit: 30_000
        }))
    );
    assert_eq!(cli.calls(), 2);
    // six hours later the window has rolled on
    w.clock.advance(6 * 3_600_000);
    cli.push_text(&answer(&["r1"]), 3_000, 500);
    assert!(w
        .llm(&conn)
        .call(&spec(&schema, &third), &route(&cli))
        .unwrap()
        .answered()
        .is_some());

    // local model: 240 busy minutes per day
    set_mode(&conn, "local");
    let local =
        Account::create(&conn, "ollama", Billing::FreeLocal, None, w.clock.now_ms()).unwrap();
    let near = FakeProvider::local("ollama", "llama3.1:8b");
    let now = w.clock.now_ms();
    let busy = |minutes: i64| {
        budget::record(
            &conn,
            &UsageRow {
                account_id: &local.id,
                run_id: None,
                job_id: None,
                step: "extract_conv",
                model: "llama3.1:8b",
                usage: Usage::default(),
                batch_api: false,
                cost_usd: 0.0,
                duration_ms: minutes * 60_000,
                at_ms: now - 1_000,
            },
        )
        .unwrap();
    };
    busy(239);
    near.push_text(&answer(&["r1"]), 100, 10);
    assert!(w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&near))
        .unwrap()
        .answered()
        .is_some());
    busy(1);
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &other), &route(&near))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::BusyMinutes {
            used: 240,
            limit: 240
        }))
    );
    assert_eq!(near.calls(), 1);
}

#[test]
fn a_subscription_that_reports_its_limit_is_paused() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let sub = Account::create(&conn, "claude_cli", Billing::Quota, None, noon()).unwrap();
    conn.execute(
        "UPDATE ai_accounts SET quota_tokens = 1000000 WHERE id = ?1",
        [&sub.id],
    )
    .unwrap();
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let cli = FakeProvider::remote("claude_cli", "subscription");

    // the tool names its reset: paused until then, no backoff loop
    cli.push(Err(ProviderError::Busy {
        status: 429,
        retry_after_s: Some(120),
    }));
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&cli))
        .unwrap()
        .answered()
        .unwrap();
    let until_ms = noon() + 120_000;
    assert_eq!(
        res.fallback[0].kind,
        FallbackKind::Budget(BudgetRefusal::AccountPaused { until_ms })
    );
    assert_eq!(cli.calls(), 1);
    assert!(
        w.naps.0.lock().unwrap().is_empty(),
        "no waiting against a used-up window"
    );
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&cli))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::Budget(BudgetRefusal::AccountPaused { until_ms }))
    );
    assert_eq!(cli.calls(), 1);

    // after the reset it runs again; a limit without a reset time pauses for an hour
    w.clock.set(until_ms);
    cli.push(Err(ProviderError::Busy {
        status: 429,
        retry_after_s: None,
    }));
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&cli))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(
        res.fallback[0].kind,
        FallbackKind::Budget(BudgetRefusal::AccountPaused {
            until_ms: until_ms + 3_600_000
        })
    );
    w.clock.advance(3_600_000);
    cli.push_text(&answer(&["r1"]), 100, 10);
    assert!(w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&cli))
        .unwrap()
        .answered()
        .is_some());
    assert_eq!(cli.calls(), 3);
}

// ------------------------------------------------------------------------- the call that goes through

#[test]
#[allow(clippy::too_many_lines, reason = "one scenario, step by step")]
fn a_call_that_passes_every_gate_and_its_accounting() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let acc = account(&conn, "anthropic", Some(100.0));
    let schema = schema();
    let persons = vec!["Anna Keller".to_string()];
    let records = [
        user("rec_A", "Anna Keller will die Notes direkt als Obsidian Canvas, schreib ihr an anna@example.test"),
        SourceRecord::derived("rec_B", "assistant", "Ich baue den Canvas-Export.", AiAccess::All),
    ];
    let fake = remote();
    fake.push(Ok(LlmResponse {
        text: json!({"items": [
            {"r": "r1", "label": "\u{2039}person:P1\u{203a} wants canvas export", "confidence": 0.9,
             "quote": "\u{2039}person:P1\u{203a} will die notes direkt als obsidian canvas"},
            {"r": "r2", "label": "plan", "quote": "this sentence is not in the record"}
        ]})
        .to_string(),
        usage: Usage {
            tokens_in: 2_000,
            tokens_cached: 1_500,
            tokens_cache_write: 0,
            tokens_out: 80,
        },
        model: "test-model-2026".into(),
        stop: Stop::End,
    }));
    // every clock read moves 250 ms: one request takes 250 ms
    let clock = TestClock::new(noon(), 250);
    let llm = Llm {
        clock: &clock,
        ..w.llm(&conn)
    };
    let mut s = spec(&schema, &records);
    s.known_persons = &persons;
    s.context = Some("project: CORTEX");
    s.run_id = None;
    s.job_id = Some("job_test");
    let res = llm.call(&s, &route(&fake)).unwrap().answered().unwrap();

    // what left: preamble first, data in its blocks, names and addresses replaced
    let seen = fake.seen();
    assert_eq!(seen.len(), 1);
    let req = &seen[0].request;
    assert!(req.system.starts_with("You are a component of CORTEX"));
    assert!(req.system.ends_with("Label every record."));
    assert_eq!(req.messages.len(), 1);
    assert_eq!(req.messages[0].role, Role::User);
    let body = &req.messages[0].content;
    assert!(body.starts_with(
        "<context>\nproject: CORTEX\n</context>\n<records>\n<r id=\"r1\" speaker=\"user\""
    ));
    assert!(body.ends_with("</records>\n<task> Return JSON matching the schema. </task>"));
    assert!(
        body.contains("\u{2039}person:P1\u{203a} will die Notes")
            && body.contains("an \u{2039}email\u{203a}</r>")
    );
    assert!(!body.contains("Keller") && !body.contains("example.test"));
    assert_eq!((req.max_tokens, req.temperature), (1_800, 0.0));
    assert_eq!(req.schema.as_ref(), Some(&schema));

    // what came back: names restored, the quote found with offsets, the invented quote dropped
    assert_eq!(res.parts.len(), 1);
    let part = &res.parts[0];
    assert!(!part.cached);
    assert_eq!(part.model, "test-model-2026");
    assert_eq!(part.handles["r1"], "rec_A");
    assert_eq!(part.handles["r2"], "rec_B");
    assert_eq!(
        part.value["items"][0]["label"],
        "Anna Keller wants canvas export"
    );
    assert_eq!(
        part.value["items"],
        json!([{"r": "r1", "label": "Anna Keller wants canvas export", "confidence": 0.9,
                "quote": "Anna Keller will die notes direkt als obsidian canvas",
                "quote_start": 0, "quote_end": 53, "record_id": "rec_A"}])
    );
    assert_eq!((part.evidence.verified, part.evidence.dropped), (1, 1));
    assert_eq!(part.unknown_handles, 0);
    assert_eq!(part.record_id("r2"), Some("rec_B"));

    // accounting: (2 000 - 1 500) * 10 + 1 500 * 10 + 80 * 50 = 24 000 micro-dollars
    assert!((res.cost - 0.024).abs() < 1e-12);
    assert_eq!(res.usage.tokens_in, 2_000);
    assert_eq!(res.provider_calls, 1);
    let row: (String, String, String, i64, i64, i64, f64, i64, Option<String>) = conn
        .query_row(
            "SELECT account_id, step, model, tokens_in, tokens_cached, tokens_out, cost_usd, duration_ms, job_id FROM ai_usage",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
        )
        .unwrap();
    assert_eq!(
        (row.0, row.1.as_str(), row.2.as_str()),
        (acc.id, "classify", "test-model")
    );
    assert_eq!((row.3, row.4, row.5, row.7), (2_000, 1_500, 80, 250));
    assert!((row.6 - 0.024).abs() < 1e-12);
    assert_eq!(row.8.as_deref(), Some("job_test"));
    // the egress log knows where and how much, never what
    let (host, segments, outcome): (String, i64, String) = conn
        .query_row(
            "SELECT destination_host, segments, outcome FROM egress_log",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (host.as_str(), segments, outcome.as_str()),
        ("fake.invalid", 2, "sent")
    );
}

#[test]
fn cache_hit_means_no_provider_call() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    account(&conn, "anthropic", Some(100.0));
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let fake = remote();
    fake.push_text(&answer(&["r1"]), 100, 10);

    let first = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert!(!first.parts[0].cached);
    assert_eq!((fake.calls(), usage_rows(&conn)), (1, 1));

    // the same call again: answered from the cache, nobody is called, nothing is paid
    let again = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert!(again.parts[0].cached);
    assert_eq!(again.parts[0].value, first.parts[0].value);
    assert_eq!((again.provider_calls, again.cost), (0, 0.0));
    assert_eq!((fake.calls(), usage_rows(&conn)), (1, 1));

    // a hit even when the budget is used up: it costs nothing
    let acc = Account::for_provider(&conn, "anthropic").unwrap().unwrap();
    spend(&conn, &acc, "classify", 100.0, noon());
    let paused = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert!(paused.parts[0].cached);
    conn.execute("DELETE FROM ai_usage WHERE cost_usd = 100.0", [])
        .unwrap();

    // a new prompt version, another model or another input is a new key
    let mut s = spec(&schema, &records);
    s.prompt_version = "classify.v3";
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(
        !w.llm(&conn)
            .call(&s, &route(&fake))
            .unwrap()
            .answered()
            .unwrap()
            .parts[0]
            .cached
    );
    let other_model = FakeProvider::remote("anthropic", "other-model").with_price(cheap());
    other_model.push_text(&answer(&["r1"]), 100, 10);
    assert!(
        !w.llm(&conn)
            .call(&spec(&schema, &records), &route(&other_model))
            .unwrap()
            .answered()
            .unwrap()
            .parts[0]
            .cached
    );
    let changed = [user("rec_A", "an idea about canvas import")];
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(
        !w.llm(&conn)
            .call(&spec(&schema, &changed), &route(&fake))
            .unwrap()
            .answered()
            .unwrap()
            .parts[0]
            .cached
    );
    assert_eq!((fake.calls(), other_model.calls()), (3, 1));

    // but the gates still stand in front of the cache
    set_mode(&conn, "no_ai");
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::ModeNoAi));
}

// --------------------------------------------------------------------------------- the retry ladder

fn four() -> [SourceRecord; 4] {
    [
        user("rec_1", "first idea"),
        user("rec_2", "second idea"),
        user("rec_3", "third idea"),
        user("rec_4", "fourth idea"),
    ]
}

fn ready(w: &World) -> std::sync::MutexGuard<'_, Connection> {
    let conn = w.db.writer();
    set_mode(&conn, "api");
    account(&conn, "anthropic", Some(100.0));
    conn
}

#[test]
fn ladder_rung_2_repair_message() {
    let w = World::new();
    let conn = ready(&w);
    let schema = schema();
    let records = four();
    let fake = remote();
    // six problems; the repair message names five
    fake.push_text(
        &json!({"items": [
            {"r": "r1"}, {"r": "r2", "label": 3}, {"r": "r9", "label": "x"},
            {"r": "r3", "label": "x", "confidence": 2}, {"r": "r4", "label": "x", "extra": 1},
            {"label": "x"}
        ]})
        .to_string(),
        100,
        40,
    );
    fake.push_text(&answer(&["r1", "r2", "r3", "r4"]), 150, 40);
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(
        (res.parts.len(), res.fallback.len(), fake.calls()),
        (1, 0, 2)
    );
    assert_eq!(usage_rows(&conn), 2);
    assert_eq!(res.usage.tokens_in, 250);

    let seen = fake.seen();
    let (first, second) = (&seen[0].request, &seen[1].request);
    assert_eq!(first.messages.len(), 1);
    // same call, the old output as an assistant turn, then the repair message
    assert_eq!(second.system, first.system);
    assert_eq!(second.messages.len(), 3);
    assert_eq!(second.messages[0], first.messages[0]);
    assert_eq!(second.messages[1].role, Role::Assistant);
    assert!(second.messages[1]
        .content
        .starts_with("{\"items\":[{\"r\":\"r1\"}"));
    assert_eq!(second.messages[2].role, Role::User);
    let repair = &second.messages[2].content;
    assert!(repair.starts_with("Your previous output was invalid: $.items[0]: missing \"label\"; "));
    assert!(repair.ends_with(". Return the corrected JSON only."));
    assert_eq!(
        repair.matches("; ").count(),
        4,
        "at most five messages: {repair}"
    );
}

#[test]
fn ladder_rung_3_halves_and_rung_4_stronger_tier() {
    let w = World::new();
    let conn = ready(&w);
    let schema = schema();
    let records = four();
    let light = remote();
    let strong = FakeProvider::remote("anthropic", "strong-model")
        .with_price(Price::per_million(30.0, 150.0, None, None));
    // rung 1 and 2 fail, the first half fails on the light model, the second half is fine
    light.push_text("I cannot do that.", 100, 5);
    light.push_text("{\"items\": 7}", 100, 5);
    light.push_text("{\"items\": [{\"r\": \"r3\", \"label\": \"x\"}]}", 60, 5);
    light.push_text(&answer(&["r3", "r4"]), 60, 20);
    strong.push_text(&answer(&["r1", "r2"]), 60, 20);
    let r = Route {
        provider: &light,
        escalate: Some(&strong),
        local_available: true,
    };
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &r)
        .unwrap()
        .answered()
        .unwrap();

    assert_eq!((light.calls(), strong.calls()), (4, 1));
    assert_eq!(res.provider_calls, 5);
    assert!(res.fallback.is_empty(), "{:?}", res.fallback);
    // two answers, one per half; the first from the stronger model
    assert_eq!(res.parts.len(), 2);
    assert_eq!(
        res.parts[0].handles.values().collect::<Vec<_>>(),
        ["rec_1", "rec_2"]
    );
    assert_eq!(
        res.parts[1].handles.values().collect::<Vec<_>>(),
        ["rec_3", "rec_4"]
    );
    assert_eq!(
        (res.parts[0].model.as_str(), res.parts[1].model.as_str()),
        ("strong-model", "test-model")
    );

    let seen = light.seen();
    // rung 3: each half alone, without a repair turn, handles kept
    let third = &seen[2].request.messages;
    assert_eq!(third.len(), 1);
    assert!(third[0].content.contains("<r id=\"r1\"") && third[0].content.contains("<r id=\"r2\""));
    assert!(!third[0].content.contains("<r id=\"r3\""));
    let fourth = &seen[3].request.messages[0].content;
    assert!(
        fourth.contains("<r id=\"r3\"")
            && fourth.contains("<r id=\"r4\"")
            && !fourth.contains("<r id=\"r1\"")
    );
    // rung 4: the failed half on the stronger model
    let up = &strong.seen()[0].request.messages[0].content;
    assert!(
        up.contains("<r id=\"r1\"") && up.contains("<r id=\"r2\"") && !up.contains("<r id=\"r3\"")
    );
    // the half answered for a record it was not given: r3 is not a handle of the first half
    assert_eq!(usage_rows(&conn), 5);
    let strong_cost: f64 = conn
        .query_row(
            "SELECT cost_usd FROM ai_usage WHERE model = 'strong-model'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // 60 * 30 + 20 * 150 = 4 800 micro-dollars
    assert!((strong_cost - 0.0048).abs() < 1e-12);
}

#[test]
fn ladder_end_units_are_handed_back_for_the_no_ai_way() {
    let w = World::new();
    let conn = ready(&w);
    let schema = schema();
    let records = four();
    let light = remote();
    let strong = FakeProvider::remote("anthropic", "strong-model").with_price(cheap());
    for _ in 0..3 {
        light.push_text("{}", 50, 2);
    }
    light.push_text(&answer(&["r3", "r4"]), 50, 10);
    strong.push_text("{\"items\": [{\"r\": \"r1\"}]}", 50, 5);
    let r = Route {
        provider: &light,
        escalate: Some(&strong),
        local_available: true,
    };
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &r)
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!((light.calls(), strong.calls()), (4, 1));
    assert_eq!(res.parts.len(), 1);
    assert_eq!(res.fallback.len(), 1);
    assert_eq!(res.fallback[0].record_ids, ["rec_1", "rec_2"]);
    assert_eq!(
        res.fallback[0].kind,
        FallbackKind::Invalid(vec!["$.items[0]: missing \"label\"".into()])
    );

    // without a stronger tier, and with one record that cannot be halved: rung 1, rung 2, then back
    let single = [user("rec_solo", "a single idea")];
    let alone = remote();
    alone.push_text("nope", 10, 1);
    alone.push_text("still nope", 10, 1);
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &single), &route(&alone))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(alone.calls(), 2);
    assert!(res.parts.is_empty(), "{:?}", res.parts);
    assert_eq!(res.fallback[0].record_ids, ["rec_solo"]);
    assert_eq!(
        res.fallback[0].kind,
        FallbackKind::Invalid(vec!["no JSON object in the answer".into()])
    );
    // nothing invalid was cached
    let cached: i64 = conn
        .query_row("SELECT count(*) FROM llm_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cached, 1);
}

#[test]
fn busy_answers_have_their_own_backoff_and_use_no_rung() {
    let w = World::new();
    let conn = ready(&w);
    let schema = schema();
    let records = four();
    let fake = remote();
    fake.push(Err(ProviderError::Busy {
        status: 429,
        retry_after_s: None,
    }));
    fake.push(Err(ProviderError::Busy {
        status: 529,
        retry_after_s: Some(7),
    }));
    fake.push(Err(ProviderError::Network("timeout".into())));
    fake.push_text(&answer(&["r1", "r2", "r3", "r4"]), 100, 10);
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!((res.parts.len(), fake.calls()), (1, 4));
    // min(60 s, 2^attempt s) * (0.5 + 0.5); the second wait is the provider's retry-after
    assert_eq!(*w.naps.0.lock().unwrap(), [1_000, 7_000, 4_000]);
    // every request is the first rung: one turn, no repair message
    assert!(fake.seen().iter().all(|c| c.request.messages.len() == 1));
    // only the answered request was paid; the log has all four
    assert_eq!(usage_rows(&conn), 1);
    let (sent, failed): (i64, i64) = conn
        .query_row(
            "SELECT sum(outcome = 'sent'), sum(outcome = 'failed') FROM egress_log",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((sent, failed), (1, 3));

    // six busy answers: the unit fails with the reason, after five waits
    w.naps.0.lock().unwrap().clear();
    let down = remote();
    for _ in 0..8 {
        down.push(Err(ProviderError::Busy {
            status: 503,
            retry_after_s: None,
        }));
    }
    let other = [user("rec_X", "something else")];
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &other), &route(&down))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(down.calls(), 6);
    assert_eq!(
        *w.naps.0.lock().unwrap(),
        [1_000, 2_000, 4_000, 8_000, 16_000]
    );
    assert_eq!(
        res.fallback[0].kind,
        FallbackKind::Provider("rate limited or overloaded (HTTP 503)".into())
    );

    // an error that waiting does not cure is not retried at all
    let broken = remote();
    broken.push(Err(ProviderError::Auth(401)));
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &other), &route(&broken))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(broken.calls(), 1);
    assert!(matches!(res.fallback[0].kind, FallbackKind::Provider(_)));
}

#[test]
fn a_declined_answer_and_a_budget_stop_inside_the_ladder() {
    let w = World::new();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    let schema = schema();
    let records = four();

    // the model declines: no repair, no halves
    account(&conn, "anthropic", Some(100.0));
    let fake = remote();
    fake.push(Ok(LlmResponse {
        text: String::new(),
        usage: Usage {
            tokens_in: 90,
            ..Usage::default()
        },
        model: "test-model".into(),
        stop: Stop::Refusal,
    }));
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(fake.calls(), 1);
    assert_eq!(res.fallback[0].kind, FallbackKind::Declined);
    assert_eq!(res.fallback[0].record_ids.len(), 4);

    // the budget runs out between rung 1 and rung 2: the unit waits, no further request
    let pricey = FakeProvider::remote("openai", "big-model")
        .with_price(Price::per_million(1_000.0, 5_000.0, None, None));
    account(&conn, "openai", Some(12.0));
    // rung 1 really costs 1 000 * 0.001 + 300 * 0.005 = 2.5; 10.8 - 2.5 = 8.3 left for the pipeline,
    // less than the 9 the next request may cost
    pricey.push_text("not json", 1_000, 300);
    pricey.push_text(&answer(&["r1", "r2", "r3", "r4"]), 1_000, 300);
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&pricey))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(pricey.calls(), 1);
    assert!(res.parts.is_empty(), "{:?}", res.parts);
    assert_eq!(res.fallback.len(), 1);
    assert!(matches!(
        res.fallback[0].kind,
        FallbackKind::Budget(BudgetRefusal::WouldExceed { .. })
    ));
    assert!((res.cost - 2.5).abs() < 1e-9);
}

#[test]
fn input_over_the_limit_is_halved_before_anything_is_sent() {
    let w = World::new();
    let conn = ready(&w);
    let schema = schema();
    let long = "wort ".repeat(120);
    let records = [
        user("rec_1", &long),
        user("rec_2", &long),
        user("rec_3", &long),
        user("rec_4", &long),
    ];
    let fake = remote();
    fake.push_text(&answer(&["r1", "r2"]), 100, 10);
    fake.push_text(&answer(&["r3", "r4"]), 100, 10);
    let mut s = spec(&schema, &records);
    // the system prompt has about 200 words, a record 125: two records fit, four do not
    s.max_input_tokens = 520;
    let res = w
        .llm(&conn)
        .call(&s, &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(
        (fake.calls(), res.parts.len(), res.fallback.len()),
        (2, 2, 0)
    );
    assert!(fake
        .seen()
        .iter()
        .all(|c| Words.count(&c.request.outgoing_text()) <= 520));

    // one record alone over the limit cannot be sent
    s.max_input_tokens = 250;
    let res = w
        .llm(&conn)
        .call(&s, &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(fake.calls(), 2);
    assert_eq!(res.fallback.len(), 4);
    assert!(res
        .fallback
        .iter()
        .all(|f| f.kind == FallbackKind::TooLarge && f.record_ids.len() == 1));
}

#[test]
fn providers_without_schema_support_and_schemas_the_validator_cannot_check() {
    let w = World::new();
    let conn = ready(&w);
    let schema = schema();
    let records = [user("rec_A", "an idea about canvas export")];
    let plain = remote().with_caps(Caps::default());
    plain.push_text(
        &format!("Here is the JSON:\n```json\n{}\n```", answer(&["r1"])),
        100,
        10,
    );
    let res = w
        .llm(&conn)
        .call(&spec(&schema, &records), &route(&plain))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(
        res.parts[0].value,
        json!({"items": [{"r": "r1", "label": "idea", "record_id": "rec_A"}]})
    );
    let system = &plain.seen()[0].request.system;
    assert!(system.contains("JSON schema of the answer:\n{\"type\":\"object\""));

    // a schema with a keyword outside the validator is refused before any gate
    let odd = json!({"type": "object", "not": {"required": ["x"]}});
    let fake = remote();
    let err = w
        .llm(&conn)
        .call(&spec(&odd, &records), &route(&fake))
        .unwrap_err();
    assert!(err
        .to_string()
        .contains("keywords the validator does not cover: not"));
    assert_eq!(fake.calls(), 0);
}

// ------------------------------------------------------------------------------------- the estimate

#[test]
fn a_large_run_is_refused_until_the_yes_is_given() {
    let w = World::new();
    let conn = w.db.writer();
    let light = Price::per_million(1.0, 5.0, Some(0.10), None);
    // 30 000 records with 180 tokens each: 750 calls, $10.04 (worked out in the unit test)
    let texts: Vec<String> = (0..3).map(|_| "wort ".repeat(180)).collect();
    let per_record = estimate::count_tokens(texts.iter().map(String::as_str), &Words) / 3;
    assert_eq!(per_record, 180);
    let input = StepInput::of(
        "classify",
        Mode::Api,
        30_000,
        30_000 * per_record,
        light,
        true,
    )
    .unwrap();
    let est = estimate::estimate(Mode::Api, &[input], Speed::Api { concurrency: 4 }, true);
    assert!((est.cost - 10.040_634).abs() < 1e-9);
    assert_eq!(
        est.reasons,
        [Reason::Cost, Reason::Tokens, Reason::Duration]
    );
    assert_eq!(est.headline(), "$8\u{2013}$13 \u{b7} ~19 min");

    let scope = json!({"space": null, "steps": ["classify"]});
    let refused = estimate::authorize(&conn, &est, &scope, false, noon())
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.estimate, est);
    let status = |id: &str| -> String {
        conn.query_row(
            "SELECT status FROM run_estimates WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(status(&refused.estimate_id), "pending");
    // the dialog's yes
    let ticket = estimate::decide(&conn, &refused.estimate_id, true, noon())
        .unwrap()
        .unwrap();
    assert_eq!(
        ticket.estimate_id.as_deref(),
        Some(refused.estimate_id.as_str())
    );
    assert_eq!(status(&refused.estimate_id), "approved");
    assert!(estimate::decide(&conn, &refused.estimate_id, true, noon()).is_err());
    // the flag (CLI --yes) in one step
    let ticket = estimate::authorize(&conn, &est, &scope, true, noon())
        .unwrap()
        .unwrap();
    assert_eq!(status(ticket.estimate_id.as_deref().unwrap()), "approved");
    // a no
    let again = estimate::authorize(&conn, &est, &scope, false, noon())
        .unwrap()
        .unwrap_err();
    assert!(estimate::decide(&conn, &again.estimate_id, false, noon())
        .unwrap()
        .is_none());
    assert_eq!(status(&again.estimate_id), "declined");
    let (low, high, secs): (f64, f64, i64) = conn
        .query_row(
            "SELECT cost_low, cost_high, duration_s FROM run_estimates WHERE id = ?1",
            [&again.estimate_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!((low - est.cost * 0.75).abs() < 1e-9 && (high - est.cost * 1.25).abs() < 1e-9);
    assert_eq!(secs, 1_125);

    // a small live run needs no yes and leaves no row
    let small = StepInput::of("classify", Mode::Api, 20, 20 * 180, light, true).unwrap();
    let est = estimate::estimate(Mode::Api, &[small], Speed::Api { concurrency: 4 }, true);
    assert!(!est.needs_confirmation());
    let before: i64 = conn
        .query_row("SELECT count(*) FROM run_estimates", [], |r| r.get(0))
        .unwrap();
    let ticket = estimate::authorize(&conn, &est, &scope, false, noon())
        .unwrap()
        .unwrap();
    assert_eq!(ticket.estimate_id, None);
    let after: i64 = conn
        .query_row("SELECT count(*) FROM run_estimates", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn measured_values_replace_the_starting_values() {
    let w = World::new();
    let conn = w.db.writer();
    let acc = account(&conn, "anthropic", Some(100.0));
    for (out, ms_each) in [(300u64, 4_000i64), (500, 6_000)] {
        budget::record(
            &conn,
            &UsageRow {
                account_id: &acc.id,
                run_id: None,
                job_id: None,
                step: "detect_lessons",
                model: "test-model",
                usage: Usage {
                    tokens_out: out,
                    ..Usage::default()
                },
                batch_api: false,
                cost_usd: 0.0,
                duration_ms: ms_each,
                at_ms: noon(),
            },
        )
        .unwrap();
    }
    let start = estimate::params_from_settings(&conn, "detect_lessons")
        .unwrap()
        .unwrap();
    assert_eq!(
        (start.out_per_call, start.latency_s, start.p_fixed),
        (350.0, 9.0, 2_600.0)
    );
    estimate::refresh_estimator(&conn, 200, noon()).unwrap();
    let measured = estimate::params_from_settings(&conn, "detect_lessons")
        .unwrap()
        .unwrap();
    assert_eq!(
        (measured.out_per_call, measured.latency_s, measured.p_fixed),
        (400.0, 5.0, 2_600.0)
    );
    assert_eq!(
        Speed::local_from_settings(&conn).unwrap(),
        Speed::Unmeasured
    );
    set_setting(
        &conn,
        "memory.local_bench",
        &json!({"tps_in": 420.0, "tps_out": 28.5}),
        noon(),
    )
    .unwrap();
    assert_eq!(
        Speed::local_from_settings(&conn).unwrap(),
        Speed::Local {
            tps_in: 420.0,
            tps_out: 28.5
        }
    );
}

// --------------------------------------------------------------------------- records from the store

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

/// A world with the invented Claude Code fixtures imported.
fn imported() -> World {
    let w = World::new();
    let root = w.dir.path().join("projects");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest/claude_code/projects"),
        &root,
    );
    let clock = TestClock::new(noon(), 10);
    let id = {
        let conn = w.db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&conn, "dev_TEST", None)
            .unwrap();
        let id = jobs::enqueue(
            &conn,
            "import_source",
            &json!({"root": root}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            noon(),
        )
        .unwrap();
        jobs::claim(&conn, "test", noon()).unwrap().unwrap();
        id
    };
    run::run_backlog(&w.db, &clock, &id).unwrap();
    w
}

fn space(conn: &Connection, name: &str, access: &str) -> String {
    let id = new_id("spc");
    conn.execute(
        "INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, ?2, ?2, '#AABBCC', ?3, 'user', ?4)",
        rusqlite::params![id, name, access, noon()],
    )
    .unwrap();
    id
}

#[test]
#[allow(clippy::too_many_lines, reason = "one scenario, step by step")]
fn records_from_the_store_carry_their_space_and_the_gate_follows_it() {
    let w = imported();
    let conn = w.db.writer();
    set_mode(&conn, "api");
    account(&conn, "anthropic", Some(100.0));
    let ids: Vec<String> = {
        let mut st = conn
            .prepare("SELECT id FROM records WHERE is_current = 1 AND hidden = 0 AND speaker = 'user' ORDER BY num LIMIT 3")
            .unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(ids.len(), 3);
    let wanted: Vec<&str> = ids.iter().map(String::as_str).collect();
    let schema = schema();
    let fake = remote();

    // not classified yet: no space says "all", so nothing goes to a remote provider
    let unsorted = SourceRecord::load(&conn, &wanted, AiAccess::LocalOnly).unwrap();
    assert_eq!(unsorted.len(), 3);
    assert!(unsorted
        .iter()
        .all(|r| r.space_id.is_none() && r.access == AiAccess::LocalOnly));
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &unsorted), &route(&fake))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::SpaceCap {
            allowed: Mode::Local
        })
    );

    let work = space(&conn, "Work", "all");
    let medical = space(&conn, "Medical", "local_only");
    let vault = space(&conn, "Vault", "none");
    let put = |record: &str, space: &str| {
        conn.execute(
            "UPDATE records SET space_id = ?2 WHERE id = ?1",
            [record, space],
        )
        .unwrap();
    };
    put(&ids[0], &work);
    put(&ids[1], &medical);
    put(&ids[2], &vault);
    let loaded = SourceRecord::load(&conn, &wanted, AiAccess::LocalOnly).unwrap();
    assert_eq!(
        loaded.iter().map(|r| r.access).collect::<Vec<_>>(),
        [AiAccess::All, AiAccess::LocalOnly, AiAccess::None]
    );
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &loaded), &route(&fake))
        .unwrap();
    assert_eq!(
        out,
        Outcome::Refused(Refusal::SpaceCap {
            allowed: Mode::NoAi
        })
    );
    assert_eq!(fake.calls(), 0);

    // the record of the open space goes, and its cache entry knows which record it came from
    fake.push_text(&answer(&["r1"]), 100, 10);
    let open = &loaded[..1];
    let res = w
        .llm(&conn)
        .call(&spec(&schema, open), &route(&fake))
        .unwrap()
        .answered()
        .unwrap();
    assert_eq!(res.parts[0].handles["r1"], ids[0]);
    assert_eq!(fake.calls(), 1);
    let inputs: Vec<String> = {
        let mut st = conn
            .prepare("SELECT record_id FROM llm_cache_inputs")
            .unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(inputs, [ids[0].clone()]);
    assert!(
        w.llm(&conn)
            .call(&spec(&schema, open), &route(&fake))
            .unwrap()
            .answered()
            .unwrap()
            .parts[0]
            .cached
    );

    // forget: the cached answer goes with the record's trace
    assert_eq!(cache::forget_record(&conn, &ids[0]).unwrap(), 1);
    let left: i64 = conn
        .query_row("SELECT count(*) FROM llm_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
    fake.push_text(&answer(&["r1"]), 100, 10);
    assert!(
        !w.llm(&conn)
            .call(&spec(&schema, open), &route(&fake))
            .unwrap()
            .answered()
            .unwrap()
            .parts[0]
            .cached
    );
    assert_eq!(fake.calls(), 2);

    // sealed by a marker, hidden as "not mine", or in a sealed space: taken out before sending
    conn.execute(
        "INSERT INTO sealed_markers(object_type, object_id, category, source, created_at) VALUES ('record', ?1, 'health', 'auto', ?2)",
        rusqlite::params![ids[0], noon()],
    )
    .unwrap();
    let sealed = SourceRecord::load(&conn, &wanted[..1], AiAccess::LocalOnly).unwrap();
    assert_eq!(sealed[0].sealed_category.as_deref(), Some("health"));
    let out = w
        .llm(&conn)
        .call(&spec(&schema, &sealed), &route(&fake))
        .unwrap();
    assert_eq!(out, Outcome::Refused(Refusal::NothingToSend));
    assert_eq!(fake.calls(), 2);
    // an id that is gone is simply not there
    let gone =
        SourceRecord::load(&conn, &["rec_00000000000000000000000000"], AiAccess::All).unwrap();
    assert!(gone.is_empty(), "{gone:?}");
}
