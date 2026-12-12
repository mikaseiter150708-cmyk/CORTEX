//! Learn demo record for screenshots and the demo film (never a real record): the demo corpus of the
//! invented person, decks with invented general-knowledge cards (Basic, reversed, type-in, cloze,
//! Image Occlusion), cards made from the corpus (most accepted, some left as proposals), and 120 days
//! of simulated study through the real scheduler, so the statistics, the forecast and the forgetting
//! map have something to show.
//!
//! `CORTEX_LEARN_SEED_HOME=<empty folder> CORTEX_DEMO_CORPUS=demo/out/corpus.ndjson \
//!  cargo test -p cortex-core --test learn_seed -- --ignored`, then run the service on that folder with
//! `CORTEX_HOME=<folder> CORTEX_KEY_SOURCE=file`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names,
    reason = "a test that writes a demo record"
)]

use cortex_core::clock::SystemClock;
use cortex_core::keys::KeySource;
use cortex_core::learn::fsrs::{Params, Rating};
use cortex_core::learn::sched::{Days, State};
use cortex_core::learn::store::{self, NewNote};
use cortex_core::learn::{media, suggest, Env};
use rusqlite::{params, Connection};

const DAY: i64 = 86_400_000;
/// Cards made from the record and accepted (enough for the forgetting map to read).
const FROM_RECORD: usize = 160;

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

const CELLS: &[(&str, &str)] = &[
    (
        "What do mitochondria make?",
        "ATP, the cell's energy currency",
    ),
    ("Where are proteins assembled?", "On ribosomes"),
    (
        "What does the Golgi apparatus do?",
        "Modifies, sorts and packages proteins",
    ),
    (
        "What holds the genetic material of a eukaryotic cell?",
        "The nucleus",
    ),
    (
        "What is the cell membrane made of?",
        "A phospholipid bilayer with proteins",
    ),
    (
        "Which organelle carries out photosynthesis?",
        "The chloroplast",
    ),
    ("What breaks down waste inside animal cells?", "Lysosomes"),
    (
        "What is osmosis?",
        "Diffusion of water through a semi-permeable membrane",
    ),
    (
        "What gives plant cells their rigid shape?",
        "The cell wall, made of cellulose",
    ),
    (
        "What is the cytoskeleton?",
        "A network of protein filaments that shapes and moves the cell",
    ),
];
const GENETICS: &[(&str, &str)] = &[
    ("Which bases pair in DNA?", "A with T, G with C"),
    ("What replaces thymine in RNA?", "Uracil"),
    (
        "How many chromosomes does a human cell have?",
        "46 (23 pairs)",
    ),
    (
        "What is a codon?",
        "Three bases that code for one amino acid",
    ),
    ("What does mitosis produce?", "Two identical diploid cells"),
    ("What does meiosis produce?", "Four haploid gametes"),
    ("What is an allele?", "One version of a gene"),
];
const GERMAN: &[(&str, &str)] = &[
    ("das Haus", "the house"),
    ("der Baum", "the tree"),
    ("laufen", "to run"),
    ("die Wolke", "the cloud"),
    ("vergessen", "to forget"),
    ("die Erinnerung", "the memory"),
    ("schnell", "fast"),
    ("der Schlüssel", "the key"),
    ("lernen", "to learn"),
    ("die Brücke", "the bridge"),
    ("morgen", "tomorrow"),
    ("das Gedächtnis", "the memory (faculty)"),
];
const CHEMISTRY: &[&str] = &[
    "Water boils at {{c1::100 °C}} at sea level.",
    "The pH of pure water is {{c1::7}}.",
    "Avogadro's number is about {{c1::6.022 × 10²³}} per mole.",
    "A {{c1::covalent}} bond shares electrons; an {{c2::ionic}} bond transfers them.",
    "Benzene has the formula {{c1::C₆H₆}}.",
    "{{c1::Noble gases}} have a full outer electron shell.",
];
const PHYSICS: &[(&str, &str)] = &[
    ("Speed of light in vacuum", "about 299,792 km/s"),
    ("Newton's second law", "F = m · a"),
    ("Unit of electric resistance", "the ohm (Ω)"),
    ("What does E = mc² relate?", "Mass and energy"),
];

/// A small anatomical drawing for the Image Occlusion card (made here, no outside image).
const HEART_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="420" viewBox="0 0 640 420"><rect width="640" height="420" fill="#111"/><path d="M320 380 C120 260 80 120 190 80 C250 60 300 100 320 140 C340 100 390 60 450 80 C560 120 520 260 320 380 Z" fill="#7b2a3a" stroke="#e8e8e8" stroke-width="3"/><circle cx="230" cy="170" r="34" fill="#a04050"/><circle cx="410" cy="170" r="34" fill="#a04050"/><rect x="280" y="230" width="80" height="60" fill="#5a1d2a"/><text x="70" y="40" fill="#e8e8e8" font-family="Helvetica" font-size="22">The heart, front view</text></svg>"##;

#[test]
#[ignore = "writes a demo record folder for a development service"]
fn seed_learn_demo_record() {
    let Ok(home) = std::env::var("CORTEX_LEARN_SEED_HOME") else {
        return;
    };
    let corpus = std::env::var("CORTEX_DEMO_CORPUS").expect("CORTEX_DEMO_CORPUS");
    let clock = SystemClock;
    let rec =
        cortex_core::Record::open(Some(std::path::Path::new(&home)), &KeySource::File, &clock)
            .unwrap();
    let have: i64 = rec
        .db
        .writer()
        // the demo corpus, unless it is in already (a record seeded before by another phase-8 seed
        // has entries of its own, but not the corpus: scripts/p8_one_record.sh)
        .query_row(
            "SELECT count(*) FROM sources WHERE path_or_url LIKE 'demo:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if have == 0 {
        cortex_core::ingest::demo::install(&rec.db, &clock, std::path::Path::new(&corpus), 6000)
            .unwrap();
    }
    let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
    let days = Days::new(tz, 4);
    let now = jiff::Timestamp::now().as_millisecond();
    let start = now - 120 * DAY;
    let mut w = rec.db.writer();
    let tx = w.transaction().unwrap();
    let c: &Connection = &tx;
    let env0 = Env::new(start, days.clone());
    let deck = |name: &str| store::create_deck(c, name, start).unwrap();
    let note = |deck: &str, nt: &str, fields: Vec<String>, at: i64| -> Vec<String> {
        store::add_note(
            c,
            &NewNote {
                note_type: nt.into(),
                deck_id: deck.into(),
                fields,
                created_by: "user".into(),
                ..NewNote::default()
            },
            at,
        )
        .unwrap()
        .1
    };
    // ---- decks with general knowledge
    let mut groups: Vec<(i64, Vec<String>)> = Vec::new(); // (day the deck was last studied, cards)
    let cells = deck("Biology::Cells");
    let mut v = Vec::new();
    for (q, a) in CELLS {
        v.extend(note(&cells, "basic", vec![(*q).into(), (*a).into()], start));
    }
    groups.push((0, v));
    let gen = deck("Biology::Genetics");
    let mut v = Vec::new();
    for (q, a) in GENETICS {
        v.extend(note(&gen, "basic", vec![(*q).into(), (*a).into()], start));
    }
    groups.push((0, v));
    let ger = deck("Languages::German");
    let mut v = Vec::new();
    for (i, (q, a)) in GERMAN.iter().enumerate() {
        let nt = if i % 3 == 0 {
            "basic_typed"
        } else {
            "basic_reversed"
        };
        v.extend(note(&ger, nt, vec![(*q).into(), (*a).into()], start));
    }
    groups.push((0, v));
    let chem = deck("Chemistry::General");
    let mut v = Vec::new();
    for t in CHEMISTRY {
        v.extend(note(
            &chem,
            "cloze",
            vec![(*t).into(), String::new()],
            start,
        ));
    }
    // chemistry was left alone six weeks ago: its points fade in the brain
    groups.push((100, v));
    let phys = deck("Physics");
    let mut v = Vec::new();
    for (q, a) in PHYSICS {
        v.extend(note(&phys, "basic", vec![(*q).into(), (*a).into()], start));
    }
    groups.push((0, v));
    media::put(c, "heart.svg", HEART_SVG.as_bytes(), start).unwrap();
    let anat = deck("Biology::Anatomy");
    let v = note(
        &anat,
        "image_occlusion",
        vec![
            "{{c1::image-occlusion:ellipse:left=.305:top=.324:rx=.053:ry=.081:oi=0}}\
             {{c2::image-occlusion:ellipse:left=.587:top=.324:rx=.053:ry=.081:oi=0}}\
             {{c3::image-occlusion:rect:left=.4375:top=.548:width=.125:height=.143:oi=0}}"
                .into(),
            "<img src=\"heart.svg\">".into(),
            "Name the parts".into(),
            "Atria above, ventricle below".into(),
            String::new(),
        ],
        start,
    );
    groups.push((0, v));
    // ---- cards from the record (the invented person's conversations): enough carded entries for
    // the forgetting map to read (critic round 2 L2). One project's cards were last studied 95 days
    // ago, so its region fades; the rest are studied until today.
    let recs: Vec<(String, String)> = c
        .prepare(
            "SELECT id, coalesce(project_id, '') FROM records WHERE speaker IN ('user','assistant')
             AND length(text) BETWEEN 60 AND 600 ORDER BY num LIMIT 6000",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    // the same dialogue comes back often in the corpus, so the duplicate check would leave few
    // distinct cards; the demo learns a sentence once per entry it stands in (made by the same rules
    // and checks as Learn's proposals, then accepted), so the map has enough carded entries to read
    let deck_rec = store::create_deck(c, "From my record::Projects", start).unwrap();
    let mut from_record: Vec<(String, Vec<String>)> = Vec::new();
    for (r, project) in &recs {
        if from_record.len() >= FROM_RECORD {
            break;
        }
        let src = suggest::Source::parse(&format!("record:{r}")).unwrap();
        let text = suggest::source_text(c, &src).unwrap();
        let Some(k) = suggest::candidates(c, &src, 1)
            .unwrap()
            .into_iter()
            .find_map(|cand| suggest::check(&cand, &text).ok())
        else {
            continue;
        };
        let (id, _) = store::add_note(
            c,
            &NewNote {
                note_type: k.card.note_type.clone(),
                deck_id: deck_rec.clone(),
                fields: k.card.fields.clone(),
                tags: String::new(),
                source: Some(("record".into(), r.clone())),
                quote: Some(k.card.quote.clone()),
                created_by: "ai".into(),
            },
            start,
        )
        .unwrap();
        from_record.push((project.clone(), store::accept(c, &id, start).unwrap()));
    }
    // six proposals stay open for Review, made by the real maker from later entries (one may be a
    // near duplicate, offered as a merge; the very same card is not offered at all)
    let mut open = 0;
    for (r, _) in recs.iter().rev() {
        if open >= 6 {
            break;
        }
        let made = suggest::make_cards(
            c,
            &env0,
            &format!("record:{r}"),
            "From my record::Projects",
            1,
            false,
            None,
        )
        .unwrap();
        open += made.proposals.len();
    }
    // the project with the most cards fades: studied only in the first 25 days
    let mut per: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (p, _) in &from_record {
        *per.entry(p.as_str()).or_default() += 1;
    }
    let fading = per
        .iter()
        .filter(|(p, _)| !p.is_empty())
        .max_by_key(|(p, n)| (**n, std::cmp::Reverse(**p)))
        .map(|(p, _)| (*p).to_string())
        .unwrap_or_default();
    let (fade, keep): (Vec<_>, Vec<_>) = from_record.into_iter().partition(|(p, _)| *p == fading);
    groups.push((0, keep.into_iter().flat_map(|x| x.1).collect()));
    groups.push((95, fade.into_iter().flat_map(|x| x.1).collect()));
    // ---- 120 days of study through the real scheduler
    let truth = Params::default();
    let mut rng = Rng(0x5EED_1EA2);
    for d in 0..120i64 {
        let day_at = start + d * DAY + 9 * 3_600_000;
        for (stop, cards) in &groups {
            if 120 - d <= *stop {
                continue;
            }
            let mut new_today = 0;
            for (k, id) in cards.iter().enumerate() {
                let card = store::card(c, id).unwrap();
                let t = day_at + (k as i64) * 20_000;
                let e = Env::new(t, days.clone());
                let due = match card.sched.state {
                    State::New => {
                        if new_today >= 8 || rng.f() < 0.5 {
                            false
                        } else {
                            new_today += 1;
                            true
                        }
                    }
                    State::Review => card.sched.due_at.is_some_and(|x| x < e.tomorrow_start()),
                    _ => true,
                };
                if !due || card.suspended {
                    continue;
                }
                // recall drawn from the card's own memory
                let r = match (card.sched.stability, card.sched.last_review_at) {
                    (Some(s), Some(l)) => truth.retrievability(((t - l) / DAY) as f64, s),
                    _ => 0.75,
                };
                let x = rng.f();
                let g = if x > r {
                    Rating::Again
                } else if x > r * 0.92 {
                    Rating::Hard
                } else if x < 0.08 {
                    Rating::Easy
                } else {
                    Rating::Good
                };
                let ms = 2_500 + (rng.f() * 9_000.0) as i64;
                store::answer(c, &e, id, g, Some(ms), false).unwrap();
                // learning steps within the same morning
                let mut tt = t;
                for _ in 0..3 {
                    let cs = store::card(c, id).unwrap();
                    if !matches!(cs.sched.state, State::Learning | State::Relearning) {
                        break;
                    }
                    tt = cs.sched.due_at.unwrap_or(tt) + 1_000;
                    let e2 = Env::new(tt, days.clone());
                    store::answer(c, &e2, id, Rating::Good, Some(3_000), false).unwrap();
                }
            }
        }
    }
    // nothing is buried for today
    c.execute("UPDATE cards SET buried_until = NULL", [])
        .unwrap();
    let n: i64 = c
        .query_row("SELECT count(*) FROM reviews", [], |r| r.get(0))
        .unwrap();
    let cards: i64 = c
        .query_row("SELECT count(*) FROM cards", [], |r| r.get(0))
        .unwrap();
    let props: i64 = c
        .query_row(
            "SELECT count(*) FROM card_notes WHERE accepted_at IS NULL AND rejected_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    c.execute(
        "INSERT INTO settings(key, value, updated_at) VALUES ('learn.seeded', ?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![
            format!("{{\"reviews\":{n},\"cards\":{cards},\"proposals\":{props}}}"),
            now
        ],
    )
    .unwrap();
    tx.commit().unwrap();
    println!("seeded: {cards} cards, {n} reviews, {props} open proposals");
}
