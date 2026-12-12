//! The invented person behind the demo corpus: spaces, projects, people, planned lessons,
//! changing facts, ideas and dead ends. Everything here is fiction (P15: the UI marks it as
//! "Demo corpus").

/// A life area with its share of the person's activity.
pub struct Space {
    pub key: &'static str,
    pub name: &'static str,
    pub weight: u32,
}

/// A concrete project: words it uses, when it was alive, which tool runs it.
pub struct Project {
    pub key: &'static str,
    pub name: &'static str,
    pub space: &'static str,
    /// Active window in days from the corpus start (0..270).
    pub from_day: u32,
    pub to_day: u32,
    pub weight: u32,
    pub nouns: &'static [&'static str],
    pub artefact: &'static str,
    /// Coding projects produce Claude Code sessions with tool output.
    pub code: bool,
}

pub const SPACES: &[Space] = &[
    Space {
        key: "building",
        name: "Building",
        weight: 30,
    },
    Space {
        key: "writing",
        name: "Writing",
        weight: 18,
    },
    Space {
        key: "business",
        name: "Business",
        weight: 16,
    },
    Space {
        key: "home",
        name: "Home",
        weight: 10,
    },
    Space {
        key: "medical",
        name: "Medical",
        weight: 10,
    },
    Space {
        key: "money",
        name: "Money",
        weight: 9,
    },
    Space {
        key: "resume",
        name: "Resume",
        weight: 7,
    },
];

macro_rules! p {
    ($key:literal, $name:literal, $space:literal, $from:literal, $to:literal, $w:literal, $code:literal, $art:literal, [$($n:literal),*]) => {
        Project { key: $key, name: $name, space: $space, from_day: $from, to_day: $to, weight: $w, code: $code, artefact: $art, nouns: &[$($n),*] }
    };
}

pub const PROJECTS: &[Project] = &[
    // Building
    p!(
        "atlas",
        "Atlas sync engine",
        "building",
        0,
        269,
        9,
        true,
        "sync engine",
        [
            "conflict resolver",
            "change log",
            "SQLite schema",
            "merge queue",
            "device clock",
            "replication test"
        ]
    ),
    p!(
        "tidepool",
        "Tidepool mobile app",
        "building",
        20,
        180,
        6,
        true,
        "mobile app",
        [
            "onboarding screen",
            "offline cache",
            "push setting",
            "tab bar",
            "login flow",
            "crash report"
        ]
    ),
    p!(
        "lantern",
        "Lantern CLI",
        "building",
        40,
        140,
        4,
        true,
        "command line tool",
        [
            "argument parser",
            "help text",
            "config file",
            "exit code",
            "shell completion",
            "progress bar"
        ]
    ),
    p!(
        "harbor",
        "Harbor website",
        "building",
        5,
        95,
        3,
        true,
        "website",
        [
            "landing page",
            "pricing table",
            "hero image",
            "contact form",
            "footer",
            "page speed"
        ]
    ),
    p!(
        "quill",
        "Quill editor plugin",
        "building",
        100,
        230,
        4,
        true,
        "editor plugin",
        [
            "markdown parser",
            "shortcut map",
            "autocomplete",
            "settings panel",
            "undo stack",
            "plugin manifest"
        ]
    ),
    p!(
        "orbit",
        "Orbit dashboard",
        "building",
        150,
        269,
        5,
        true,
        "dashboard",
        [
            "chart legend",
            "date filter",
            "export button",
            "load time",
            "colour scale",
            "table view"
        ]
    ),
    p!(
        "pebble",
        "Pebble firmware",
        "building",
        60,
        120,
        2,
        true,
        "firmware",
        [
            "sensor driver",
            "battery budget",
            "sleep mode",
            "flash layout",
            "bootloader",
            "serial log"
        ]
    ),
    p!(
        "sundial",
        "Sundial scheduler",
        "building",
        180,
        269,
        3,
        true,
        "scheduler",
        [
            "cron parser",
            "retry policy",
            "job queue",
            "time zone",
            "lease timeout",
            "dead letter queue"
        ]
    ),
    p!(
        "kiln",
        "Kiln build system",
        "building",
        30,
        250,
        4,
        true,
        "build system",
        [
            "render farm",
            "cache key",
            "build graph",
            "artifact store",
            "long render",
            "signing step"
        ]
    ),
    // Writing
    p!(
        "salt",
        "Novel: The Salt Archive",
        "writing",
        0,
        269,
        6,
        false,
        "novel",
        [
            "chapter seven",
            "the archivist",
            "salt mine",
            "flashback",
            "ending",
            "point of view"
        ]
    ),
    p!(
        "slowtools",
        "Essay series: Slow Tools",
        "writing",
        30,
        200,
        3,
        false,
        "essay",
        [
            "opening line",
            "argument",
            "footnote",
            "counterexample",
            "title",
            "closing paragraph"
        ]
    ),
    p!(
        "fieldnotes",
        "Newsletter: Field Notes",
        "writing",
        0,
        269,
        4,
        false,
        "newsletter",
        [
            "subject line",
            "intro",
            "link roundup",
            "subscriber count",
            "sign-off",
            "send time"
        ]
    ),
    p!(
        "glasshouse",
        "Short story: Glasshouse",
        "writing",
        120,
        170,
        2,
        false,
        "short story",
        [
            "first scene",
            "dialogue",
            "greenhouse",
            "twist",
            "word count",
            "last line"
        ]
    ),
    p!(
        "thesis",
        "Thesis: Memory and Machines",
        "writing",
        10,
        269,
        5,
        false,
        "thesis",
        [
            "literature review",
            "research question",
            "method chapter",
            "interview data",
            "citation",
            "abstract"
        ]
    ),
    p!(
        "talk",
        "Talk: Local-first software",
        "writing",
        200,
        245,
        2,
        false,
        "talk",
        [
            "slide deck",
            "demo",
            "speaker notes",
            "opening story",
            "Q and A",
            "time limit"
        ]
    ),
    p!(
        "chapbook",
        "Poetry chapbook",
        "writing",
        90,
        160,
        1,
        false,
        "chapbook",
        [
            "sequence",
            "line break",
            "cover",
            "epigraph",
            "print run",
            "title poem"
        ]
    ),
    // Business
    p!(
        "unifolio",
        "Unifolio pricing",
        "business",
        0,
        210,
        5,
        false,
        "pricing page",
        [
            "tier",
            "annual discount",
            "free plan",
            "VAT",
            "churn",
            "upgrade path"
        ]
    ),
    p!(
        "meridian",
        "Client: Meridian Bakery",
        "business",
        15,
        120,
        3,
        false,
        "proposal",
        [
            "order form",
            "delivery area",
            "logo",
            "invoice",
            "menu card",
            "deadline"
        ]
    ),
    p!(
        "vela",
        "Client: Vela Studios",
        "business",
        110,
        269,
        4,
        false,
        "contract",
        [
            "scope",
            "milestone",
            "retainer",
            "kickoff call",
            "deliverable",
            "change request"
        ]
    ),
    p!(
        "grant",
        "Grant application",
        "business",
        60,
        130,
        2,
        false,
        "grant application",
        [
            "budget table",
            "impact section",
            "letter of support",
            "timeline",
            "eligibility",
            "submission"
        ]
    ),
    p!(
        "northlight",
        "Partnership with Northlight",
        "business",
        140,
        269,
        2,
        false,
        "partnership memo",
        [
            "revenue share",
            "co-marketing",
            "term sheet",
            "pilot",
            "exclusivity",
            "intro call"
        ]
    ),
    p!(
        "contractor",
        "Hiring a contractor",
        "business",
        170,
        240,
        2,
        false,
        "job post",
        [
            "hourly rate",
            "trial task",
            "interview",
            "portfolio",
            "contract",
            "start date"
        ]
    ),
    // Home
    p!(
        "kitchen",
        "Kitchen renovation",
        "home",
        20,
        150,
        3,
        false,
        "renovation plan",
        [
            "countertop",
            "cabinet",
            "tiles",
            "electrician",
            "budget",
            "floor plan"
        ]
    ),
    p!(
        "garden",
        "Garden plan",
        "home",
        30,
        190,
        2,
        false,
        "garden plan",
        [
            "raised bed",
            "tomatoes",
            "compost",
            "watering",
            "shade",
            "seed list"
        ]
    ),
    p!(
        "moving",
        "Moving to Winterthur",
        "home",
        160,
        240,
        3,
        false,
        "moving checklist",
        [
            "new flat",
            "lease",
            "movers",
            "address change",
            "boxes",
            "internet contract"
        ]
    ),
    p!(
        "bike",
        "Bike repair",
        "home",
        50,
        90,
        1,
        false,
        "repair note",
        [
            "brake pads",
            "chain",
            "gear cable",
            "tyre",
            "torque",
            "bottom bracket"
        ]
    ),
    p!(
        "bookshelf",
        "Bookshelf build",
        "home",
        200,
        250,
        1,
        false,
        "build plan",
        [
            "oak boards",
            "shelf pins",
            "wall anchor",
            "finish",
            "cut list",
            "dimensions"
        ]
    ),
    // Medical
    p!(
        "knee",
        "Knee physio",
        "medical",
        0,
        200,
        3,
        false,
        "exercise plan",
        [
            "squat depth",
            "pain scale",
            "physio session",
            "stretch",
            "ice",
            "progress"
        ]
    ),
    p!(
        "sleep",
        "Sleep log",
        "medical",
        0,
        269,
        3,
        false,
        "sleep log",
        [
            "bedtime",
            "caffeine",
            "screen time",
            "wake up",
            "nap",
            "sleep score"
        ]
    ),
    p!(
        "allergy",
        "Allergy notes",
        "medical",
        40,
        120,
        1,
        false,
        "allergy diary",
        [
            "pollen",
            "antihistamine",
            "symptoms",
            "season",
            "nasal spray",
            "trigger"
        ]
    ),
    p!(
        "running",
        "Running plan",
        "medical",
        30,
        269,
        3,
        false,
        "training plan",
        ["long run", "interval", "pace", "rest day", "shoes", "race day"]
    ),
    p!(
        "eyes",
        "Eye exam follow-up",
        "medical",
        150,
        190,
        1,
        false,
        "follow-up note",
        [
            "prescription",
            "screen distance",
            "dry eyes",
            "drops",
            "appointment",
            "blue light"
        ]
    ),
    // Money
    p!(
        "tax",
        "Tax return 2026",
        "money",
        0,
        110,
        3,
        false,
        "tax return",
        [
            "deduction",
            "receipts",
            "home office",
            "deadline",
            "advisor",
            "income statement"
        ]
    ),
    p!(
        "budget",
        "Budget tracker",
        "money",
        0,
        269,
        3,
        false,
        "budget",
        [
            "category",
            "monthly limit",
            "savings rate",
            "subscription",
            "spreadsheet",
            "rent"
        ]
    ),
    p!(
        "pension",
        "Pension research",
        "money",
        90,
        160,
        1,
        false,
        "pension notes",
        [
            "pillar 3a",
            "fund fee",
            "contribution",
            "risk",
            "provider",
            "tax benefit"
        ]
    ),
    p!(
        "invoicing",
        "Freelance invoicing",
        "money",
        10,
        269,
        2,
        false,
        "invoice",
        [
            "invoice number",
            "payment term",
            "reminder",
            "currency",
            "QR bill",
            "client address"
        ]
    ),
    // Resume
    p!(
        "cv",
        "CV rewrite",
        "resume",
        40,
        130,
        2,
        false,
        "CV",
        [
            "summary",
            "experience",
            "skills",
            "education",
            "one page",
            "keywords"
        ]
    ),
    p!(
        "portfolio",
        "Portfolio site",
        "resume",
        70,
        200,
        2,
        false,
        "portfolio",
        [
            "case study",
            "project images",
            "about page",
            "contact",
            "testimonial",
            "domain"
        ]
    ),
    p!(
        "arcfield",
        "Job application: Arcfield",
        "resume",
        150,
        200,
        1,
        false,
        "cover letter",
        [
            "role",
            "hiring manager",
            "salary range",
            "interview",
            "take-home task",
            "reference"
        ]
    ),
    p!(
        "linkedin",
        "LinkedIn profile",
        "resume",
        100,
        180,
        1,
        false,
        "profile",
        [
            "headline",
            "about section",
            "featured",
            "recommendation",
            "banner",
            "posts"
        ]
    ),
];

/// People who show up again and again (hubs in the graph).
pub const PEOPLE: &[(&str, &str)] = &[
    ("Mara Lind", "editor of the novel"),
    ("Jonas Keller", "contact at Vela Studios"),
    ("Dr. Aylin Weiss", "physiotherapist"),
    ("Sam Okafor", "contractor"),
    ("Priya Natarajan", "thesis supervisor"),
    ("Theo Brandt", "owner of Meridian Bakery"),
    ("Ines Varga", "tax advisor"),
    ("Luca Ferri", "friend who runs Northlight"),
    ("Ben Adler", "co-developer of Atlas"),
    ("Kofi Mensah", "designer of Tidepool"),
    ("Elif Demir", "runs the Tidepool test group"),
];

/// A lesson the person teaches the AI by correcting it, with the moments it gets corrected.
pub struct PlannedLesson {
    pub key: &'static str,
    pub project: &'static str,
    pub rule: &'static str,
    /// What the AI does wrong (said by the assistant right before the correction).
    pub mistake: &'static str,
    /// How the person corrects it (several phrasings, used in order).
    pub corrections: &'static [&'static str],
    pub severity: &'static str,
    /// `keep_doing` lessons come from praise, not from corrections.
    pub keep_doing: bool,
}

pub const LESSONS: &[PlannedLesson] = &[
    PlannedLesson {
        key: "L01",
        project: "kiln",
        severity: "critical",
        keep_doing: false,
        rule: "Ask before starting any render or build that takes longer than two minutes.",
        mistake: "I started the full render now, it should take about forty minutes.",
        corrections: &[
            "No. Before long renders, ask me first. I need the machine.",
            "I said ask first before long renders. Stop it.",
            "wtf, again a forty minute render without asking. Always ask before long renders.",
        ],
    },
    PlannedLesson {
        key: "L02",
        project: "atlas",
        severity: "high",
        keep_doing: false,
        rule: "Never commit directly to main; open a branch and a pull request.",
        mistake: "Done, I committed the fix directly to main.",
        corrections: &[
            "Don't commit to main. Always a branch and a pull request.",
            "Again on main? I told you: branch and pull request, every time.",
        ],
    },
    PlannedLesson {
        key: "L03",
        project: "fieldnotes",
        severity: "med",
        keep_doing: false,
        rule: "No emojis or illustrations in the newsletter.",
        mistake:
            "Here is the draft with a few emojis and a small illustration to make it friendlier.",
        corrections: &[
            "No emojis and no illustrations in Field Notes. Plain text only.",
            "Remove the emojis. I never want them in the newsletter.",
        ],
    },
    PlannedLesson {
        key: "L04",
        project: "salt",
        severity: "high",
        keep_doing: false,
        rule: "Do not rewrite sentences in the novel; only mark problems and explain them.",
        mistake: "I rewrote the paragraph so it flows better, here is the new version.",
        corrections: &[
            "Don't rewrite my sentences. Mark what is wrong and tell me why, I fix it myself.",
            "Stop rewriting the novel. Marks and explanations only.",
        ],
    },
    PlannedLesson {
        key: "L05",
        project: "invoicing",
        severity: "high",
        keep_doing: false,
        rule: "Invoices are in CHF, never in EUR.",
        mistake: "I prepared the invoice in EUR as usual.",
        corrections: &[
            "Wrong currency. Invoices are always in CHF.",
            "CHF, not EUR. Every invoice.",
        ],
    },
    PlannedLesson {
        key: "L06",
        project: "knee",
        severity: "critical",
        keep_doing: false,
        rule: "Never suggest uploading health notes to a cloud tool.",
        mistake: "You could upload the physio notes to a cloud tracker to share them.",
        corrections: &["No. Health notes never go to a cloud tool. Never suggest that again."],
    },
    PlannedLesson {
        key: "L07",
        project: "lantern",
        severity: "med",
        keep_doing: false,
        rule: "Write commit messages in the imperative mood.",
        mistake: "Commit message: Added the new help text and fixed exit codes.",
        corrections: &[
            "Imperative mood for commit messages: Add, Fix, not Added, Fixed.",
            "Commit messages again in past tense. Imperative, please.",
        ],
    },
    PlannedLesson {
        key: "L08",
        project: "kitchen",
        severity: "low",
        keep_doing: false,
        rule: "Use metric units in plans and measurements.",
        mistake: "The countertop should be about 8 feet long and 25 inches deep.",
        corrections: &["Metric please, I don't think in feet and inches."],
    },
    PlannedLesson {
        key: "L09",
        project: "tidepool",
        severity: "critical",
        keep_doing: false,
        rule: "Before deleting files, show the list and wait for a yes.",
        mistake: "I deleted the old asset folders to clean up the project.",
        corrections: &[
            "You deleted files without asking. Always show me the list first and wait for my yes.",
            "Never delete files without showing the list first. I lost the icons.",
        ],
    },
    PlannedLesson {
        key: "L10",
        project: "thesis",
        severity: "high",
        keep_doing: false,
        rule: "Cite only sources that are in my reading list; never invent references.",
        mistake: "I added three supporting references from 2021 that fit the argument.",
        corrections: &[
            "Those references don't exist in my list. Only cite what is in my reading list.",
            "You invented a citation again. Never make up references.",
        ],
    },
    PlannedLesson {
        key: "L11",
        project: "unifolio",
        severity: "med",
        keep_doing: false,
        rule: "Show prices without launch discounts; one normal price per plan.",
        mistake: "I added a launch discount of 30% to every tier.",
        corrections: &["No launch discounts. One normal price per plan."],
    },
    PlannedLesson {
        key: "L12",
        project: "harbor",
        severity: "med",
        keep_doing: false,
        rule: "Do not use stock photos on the website.",
        mistake: "I picked two stock photos of people working on laptops for the hero.",
        corrections: &["No stock photos. Use our own screenshots or nothing."],
    },
    PlannedLesson {
        key: "K01",
        project: "atlas",
        severity: "med",
        keep_doing: true,
        rule: "Start with a one-line summary, then the details.",
        mistake: "",
        corrections: &[
            "Perfect, exactly like this: one line summary first, then details. Keep it like that.",
            "Yes, this format is great. Summary line first, always.",
        ],
    },
    PlannedLesson {
        key: "K02",
        project: "fieldnotes",
        severity: "low",
        keep_doing: true,
        rule: "Keep newsletter intros under 80 words.",
        mistake: "",
        corrections: &["Great intro, short and clear. Keep them under 80 words like this."],
    },
    PlannedLesson {
        key: "K03",
        project: "sundial",
        severity: "med",
        keep_doing: true,
        rule: "Write a failing test before fixing a bug.",
        mistake: "",
        corrections: &["Exactly right, failing test first and then the fix. Keep doing that."],
    },
];

/// A fact that changes over time (bi-temporal contradictions).
pub struct ChangingFact {
    pub key: &'static str,
    pub subject: &'static str,
    pub predicate: &'static str,
    pub old: &'static str,
    pub new: &'static str,
    pub change_day: u32,
    pub project: &'static str,
    pub old_line: &'static str,
    pub new_line: &'static str,
}

pub const FACTS: &[ChangingFact] = &[
    ChangingFact { key: "F01", subject: "user", predicate: "lives_in", old: "Zürich", new: "Winterthur", change_day: 214, project: "moving",
        old_line: "My flat in Zürich is too small for the desk.", new_line: "I live in Winterthur now, update my address everywhere." },
    ChangingFact { key: "F02", subject: "Atlas sync engine", predicate: "desktop_framework", old: "Electron", new: "Tauri", change_day: 74, project: "atlas",
        old_line: "We ship the desktop client with Electron for now.", new_line: "Decision: we move the desktop client from Electron to Tauri. Smaller, faster, Rust core." },
    ChangingFact { key: "F03", subject: "Sam Okafor", predicate: "hourly_rate", old: "90 CHF", new: "110 CHF", change_day: 205, project: "contractor",
        old_line: "Sam charges 90 CHF per hour.", new_line: "Sam raised the rate to 110 CHF per hour from next month." },
    ChangingFact { key: "F04", subject: "user", predicate: "running_goal", old: "10 km", new: "half marathon", change_day: 160, project: "running",
        old_line: "My goal this year is a 10 km race.", new_line: "New goal: the half marathon in October." },
];

/// An idea: project, statement, first day, optional (outcome, day).
pub type Direction = (&'static str, &'static str, u32, Option<(&'static str, u32)>);

/// Ideas that appear once, some of them come back with an outcome.
pub const DIRECTIONS: &[Direction] = &[
    (
        "atlas",
        "What if the merge queue used vector clocks instead of wall time?",
        20,
        Some(("implemented", 120)),
    ),
    (
        "atlas",
        "We should try CRDTs for the change log at some point.",
        35,
        Some(("refuted", 140)),
    ),
    (
        "tidepool",
        "What if onboarding skipped the account step entirely?",
        40,
        Some(("implemented", 90)),
    ),
    (
        "kiln",
        "Maybe the render farm could share a content-addressed cache.",
        50,
        None,
    ),
    (
        "salt",
        "What if chapter seven were told by the mine itself?",
        60,
        Some(("dropped", 150)),
    ),
    (
        "thesis",
        "Hypothesis: people trust a memory more when they can see where it came from.",
        25,
        Some(("confirmed", 230)),
    ),
    (
        "fieldnotes",
        "Idea: a yearly printed edition of Field Notes.",
        70,
        None,
    ),
    (
        "unifolio",
        "What if the free plan had no limit on projects but on history?",
        45,
        Some(("implemented", 160)),
    ),
    (
        "vela",
        "We could offer Vela a retainer instead of fixed projects.",
        130,
        Some(("implemented", 175)),
    ),
    (
        "orbit",
        "Idea: the dashboard explains each chart in one plain sentence.",
        160,
        None,
    ),
    (
        "sundial",
        "What if retries used the job's own history to pick the backoff?",
        190,
        None,
    ),
    (
        "garden",
        "Maybe the raised beds can catch rain from the shed roof.",
        45,
        Some(("implemented", 100)),
    ),
    (
        "running",
        "What if long runs were by time, not by distance?",
        80,
        None,
    ),
    (
        "quill",
        "Idea: autocomplete that only suggests links to notes I wrote this month.",
        120,
        None,
    ),
    (
        "northlight",
        "We should try a shared pilot with Northlight before any contract.",
        150,
        Some(("implemented", 200)),
    ),
    (
        "talk",
        "Open the talk with the story of the lost notebook.",
        205,
        None,
    ),
];

/// Things that were tried and failed, with the reason.
pub const DEAD_ENDS: &[(&str, &str, &str, u32)] = &[
    (
        "atlas",
        "Tried syncing over WebRTC directly between devices",
        "NAT traversal failed on half of the test networks",
        55,
    ),
    (
        "atlas",
        "Tried storing the change log as one JSON file",
        "writes became too slow above 20,000 changes",
        30,
    ),
    (
        "tidepool",
        "Tried a WebView for the offline cache",
        "iOS evicted the storage after a few days",
        70,
    ),
    (
        "kiln",
        "Tried distributing renders over the office laptops",
        "they went to sleep and lost half the frames",
        90,
    ),
    (
        "salt",
        "Tried writing chapter seven in second person",
        "it felt like a manual, not a story",
        95,
    ),
    (
        "unifolio",
        "Tried usage-based pricing",
        "customers could not predict their bill",
        80,
    ),
    (
        "pebble",
        "Tried polling the sensor every second",
        "the battery lasted two days instead of a month",
        75,
    ),
    (
        "kitchen",
        "Tried ordering tiles online",
        "the colour was different from the photo",
        85,
    ),
    (
        "thesis",
        "Tried a survey instead of interviews",
        "answers were too short to say anything",
        60,
    ),
    (
        "grant",
        "Tried applying to the innovation track",
        "the project was not eligible as a sole founder",
        100,
    ),
    (
        "sleep",
        "Tried melatonin for two weeks",
        "no change in the sleep score, only vivid dreams",
        120,
    ),
    (
        "lantern",
        "Tried generating the help text from code comments",
        "the text read like an API reference",
        110,
    ),
];
