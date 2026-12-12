//! What the invented person and the assistants actually say: short dialogues per project, written
//! by hand, and threads that run over months (a question answered weeks later, a view that is
//! changed). Everything here is fiction (P15). The generator walks these dialogues instead of
//! filling nouns into templates (phase 8 critic, N13): every line is a whole, sensible English
//! sentence about its project, so extracts, quizzes and summaries made from the record read well.
//!
//! A dialogue alternates speakers and always starts with the person: `[user, assistant, user, …]`.

/// Dialogues per project key.
pub type Dialogues = &'static [&'static [&'static str]];

/// The dialogues of one project; projects without their own get [`GENERIC`].
#[must_use]
pub fn of(project: &str) -> Dialogues {
    TALKS
        .iter()
        .find(|(k, _)| *k == project)
        .map_or(GENERIC, |(_, d)| *d)
}

/// Exchanges that fit any project once its own dialogues are used up in a long conversation.
pub const GENERIC: Dialogues = &[
    &[
        "Let's pause here. What is still open from today?",
        "Two points are open. The check you wanted to run before deciding, and the message you wanted to send afterwards. Both can wait until tomorrow without blocking anything.",
    ],
    &[
        "Summarise what we decided today in three lines.",
        "First, we keep the current plan and do not add anything new this week. Second, the open question waits for the answer you asked for. Third, you look at it again on Friday.",
    ],
    &[
        "I am tired. Give me the one next step and nothing else.",
        "The next step is to write down the decision you made today, in one sentence, where you will find it again. Everything else can wait.",
    ],
    &[
        "Did I already ask you this last week?",
        "Yes, on a similar point. Last time you chose the simpler option and said you would revisit it only if it caused real trouble. Nothing suggests it has.",
    ],
];

/// A thread over time: an early line and a later line that answers or changes it.
pub struct Thread {
    pub project: &'static str,
    /// `answered` (an open question gets its answer) or `changed` (a view or number is contradicted).
    pub kind: &'static str,
    pub first_day: u32,
    pub first: &'static str,
    pub later_day: u32,
    pub later: &'static str,
}

/// Questions that get answered later and statements that are contradicted later.
pub const THREADS: &[Thread] = &[
    Thread {
        project: "atlas",
        kind: "answered",
        first_day: 70,
        first: "Open question: does the relay need to keep change batches longer than seven days, for people who are on holiday?",
        later_day: 150,
        later: "Answer to the relay question: Ben checked the logs, and no device was offline longer than 19 days. We keep batches for 30 days.",
    },
    Thread {
        project: "atlas",
        kind: "changed",
        first_day: 40,
        first: "Ben says the replication test must run on every commit, no exceptions.",
        later_day: 160,
        later: "Ben changed his mind: the replication test runs only before a release, because on every commit it blocks the queue for too long.",
    },
    Thread {
        project: "atlas",
        kind: "changed",
        first_day: 60,
        first: "The replication test takes eleven minutes on my laptop, which is why nobody runs it.",
        later_day: 130,
        later: "Since the replay is batched, the replication test takes two minutes on my laptop.",
    },
    Thread {
        project: "tidepool",
        kind: "answered",
        first_day: 45,
        first: "Still open: will Apple accept the app without a sign-in screen?",
        later_day: 95,
        later: "Apple accepted the build without a sign-in screen. The reviewer only asked for a clearer privacy note.",
    },
    Thread {
        project: "salt",
        kind: "changed",
        first_day: 30,
        first: "Mara wants the prologue cut. She says it gives away the ending.",
        later_day: 120,
        later: "Mara changed her mind about the prologue: keep it, but move the lighthouse scene to chapter two.",
    },
    Thread {
        project: "kitchen",
        kind: "answered",
        first_day: 70,
        first: "Question for Sam: can the old water pipe stay behind the new cabinets?",
        later_day: 88,
        later: "Sam answered about the pipe: it has to go, it is lead. Replacing it adds two days and about 800 CHF.",
    },
    Thread {
        project: "thesis",
        kind: "answered",
        first_day: 50,
        first: "I asked Priya whether eight interviews are enough for chapter four.",
        later_day: 75,
        later: "Priya replied: eight interviews are enough if each one is at least forty minutes and I say how I chose the people.",
    },
    Thread {
        project: "unifolio",
        kind: "changed",
        first_day: 50,
        first: "The pro plan costs 12 CHF a month. That is final.",
        later_day: 170,
        later: "We raise the pro plan to 15 CHF a month, because the history limit made it worth more than we thought.",
    },
    Thread {
        project: "knee",
        kind: "answered",
        first_day: 30,
        first: "I need to ask Dr. Weiss whether I can cycle while the knee still hurts on stairs.",
        later_day: 44,
        later: "Dr. Weiss said cycling is fine on a flat road with a low gear; stairs stay the warning sign.",
    },
    Thread {
        project: "vela",
        kind: "changed",
        first_day: 120,
        first: "Jonas said Vela needs the new site live before the end of August.",
        later_day: 165,
        later: "Jonas moved the date: Vela's site goes live in October, after their own rebrand.",
    },
    Thread {
        project: "tax",
        kind: "answered",
        first_day: 20,
        first: "Ines, can I deduct the new desk as a work cost?",
        later_day: 40,
        later: "Ines says the desk counts as a work cost because I work from home more than half of the week. Keep the receipt.",
    },
    Thread {
        project: "running",
        kind: "changed",
        first_day: 90,
        first: "Long runs stay below 15 km until the race.",
        later_day: 185,
        later: "For the half marathon the long runs go up to 18 km, two weeks before the race.",
    },
];

/// The project dialogues.
pub const TALKS: &[(&str, Dialogues)] = &[
    (
        "atlas",
        &[
            &[
                "Why is the replication test so slow? It took eleven minutes on the laptop today.",
                "Most of the time goes into starting the devices. The test creates three fresh SQLite files and replays the whole change log into each of them, about 40,000 changes. The replay writes one change per transaction, so waiting for the disk is what makes it slow.",
                "Can we batch the replay?",
                "Yes. Wrapping every 500 changes in one transaction should bring the run down to about two minutes. The order of the changes stays the same, so the test still checks exactly the same thing.",
                "Decision: batch the replay in steps of 500 and keep all three devices in the test.",
                "Done. The replay now commits every 500 changes, and the test still compares all three databases at the end.",
            ],
            &[
                "What happens when two devices edit the same note while both are offline?",
                "Both edits land in the change log with their vector clock. When the devices meet, the conflict resolver keeps the edit with the later clock and stores the other one as a conflict copy. Nothing is thrown away; both versions stay in the note's history.",
                "Ben thinks conflict copies will confuse people.",
                "That is a fair point. We could show a copy only when the two edits touch the same paragraph, and merge quietly when they touch different paragraphs. That covers most real cases and keeps the history complete.",
                "Let's do the paragraph rule. I will tell Ben.",
                "Good. I wrote the paragraph rule into the resolver's notes, with an example of two edits in different paragraphs that now merge without a copy.",
            ],
            &[
                "Remind me why the merge queue does not use wall time any more.",
                "Wall time broke when one laptop's clock ran four minutes fast: its edits always won, even when they were older. Vector clocks only count what each device has seen, so a wrong clock cannot reorder edits. The cost is a few bytes per change.",
                "Write that into the design notes so I stop asking.",
                "It is in the design notes under \"Ordering\", with the four-minute example and the size cost.",
            ],
            &[
                "How should the SQLite schema store deleted notes?",
                "Keep a row with a deleted flag and the clock of the deletion, a so-called tombstone. Without it, a device that was offline would bring the note back on its next sync. Tombstones that every device has seen can be cleaned up after 90 days.",
                "Ninety days is too long for phones with little space. Make it 30.",
                "Thirty days works if every device syncs at least once a month. A device that was away longer needs a full resync, which Atlas already supports.",
            ],
            &[
                "Is the desktop client still too big?",
                "The installer is 148 MB, and most of it is the browser engine that comes with Electron. The sync core itself is under 9 MB.",
                "Ben wants to keep Electron because the team knows it.",
                "Staying is cheaper this month. Moving to Tauri would cut the installer to about 12 MB and let the Rust core run in the same process, but the menus and the updater would have to be rewritten.",
            ],
            &[
                "Why did we stop storing the change log as one JSON file?",
                "Every write had to rewrite the whole file. Above 20,000 changes a single save took more than a second. The log now lives in SQLite as one row per change, so a write only touches the new row.",
            ],
            &[
                "How do devices find each other now that direct WebRTC is gone?",
                "They meet through a small relay that only forwards encrypted change batches. The relay never sees the content and deletes a batch once every device has fetched it. Direct connections failed on about half of the test networks because of NAT.",
                "Who pays for the relay?",
                "At the current size it fits into the smallest server plan, about 6 CHF a month. Ben estimated it stays there until about 2,000 active devices.",
            ],
            &[
                "Ben asked whether Atlas could sync attachments too, not just notes.",
                "It could, but attachments are a different problem. A note change is a few hundred bytes; a photo is several megabytes, and the relay would need storage instead of forwarding. I would sync attachments in a second phase, by content hash, so the same file is never sent twice.",
                "Agreed. Attachments wait until notes are stable.",
                "Noted as a later phase in the plan, with the content-hash idea next to it.",
            ],
        ],
    ),
    (
        "tidepool",
        &[
            &[
                "Why do new users leave Tidepool on the second onboarding screen?",
                "The second screen asks for an account before the person has seen a single tide chart. In the test with Elif's group, seven of twelve people closed the app there.",
                "Then the chart comes first and the account later.",
                "That fits. The account is only needed for sync, so it can wait until someone adds a second device.",
            ],
            &[
                "The offline cache keeps losing data on iPhones. What is going on?",
                "The cache sits in web storage, and iOS deletes that storage when the phone is short of space or the app has not been opened for a while. Native app storage is not cleared that way.",
                "Move the cache into the native store, then.",
                "That is the plan. The tide tables are small, about 2 MB per region, so the move is cheap.",
            ],
            &[
                "Kofi sent new tab bar icons. Do they work at small sizes?",
                "Four of the five read well at 24 points. The harbour icon turns into a grey blob below 28 points because of its thin masts.",
                "Ask Kofi for a simpler harbour icon.",
                "I drafted the message to Kofi: the harbour icon needs thicker lines or fewer masts to read at 24 points.",
            ],
        ],
    ),
    (
        "lantern",
        &[
            &[
                "What should Lantern do when the config file is missing?",
                "Run with the defaults and say once, on standard error, which file it looked for. Failing would punish people who never needed a config file.",
                "And when the file exists but is broken?",
                "Then stop with exit code 2 and name the line that could not be read. Guessing what a broken file meant is worse than stopping.",
            ],
            &[
                "Is the progress bar worth it for short runs?",
                "Not below about two seconds: it flickers and makes a fast tool feel slow. Lantern could show the bar only when a run takes longer than two seconds.",
                "Do that.",
                "The bar now waits two seconds before it appears, and it never appears when the output is not a terminal.",
            ],
        ],
    ),
    (
        "harbor",
        &[
            &[
                "Why is the landing page slow on phones?",
                "The hero image is a 4.2 MB photo, and the page loads it before any text. On a slow connection the headline appears after six seconds.",
                "Shrink the image and load the text first.",
                "With a compressed image of about 180 KB and the text loaded first, the headline appears in under a second on the same connection.",
            ],
            &[
                "Should the pricing table show yearly prices first?",
                "Monthly first is clearer for people who only want to try it. Yearly prices can sit next to it, with the saving written as a plain number in CHF.",
            ],
        ],
    ),
    (
        "quill",
        &[
            &[
                "Autocomplete suggests links to notes I have not opened in years. Can it be smarter?",
                "It ranks by how often a title matches, not by when you used the note. Ranking recent notes higher would fix most of it: a note you opened this month is far more likely to be the one you mean.",
                "Rank by last opened, then by match.",
                "Done. Notes opened in the last 30 days now come first, and among them the best match wins.",
            ],
            &[
                "The undo stack loses the last step after a paste. Why?",
                "A paste and the formatting that follows it are stored as two steps, but the second one replaces the first. Undo then jumps back one step too far.",
                "Fix it so one paste is one step.",
                "The paste and its formatting are now one step, and a test checks that a single undo removes exactly the pasted text.",
            ],
        ],
    ),
    (
        "orbit",
        &[
            &[
                "The dashboard takes eight seconds to load. Where does the time go?",
                "Six of the eight seconds are one query that counts every row of the events table. The charts only need daily totals, which could be kept in a small summary table.",
                "Build the summary table.",
                "With the daily summary table the dashboard loads in about 900 milliseconds, and the totals match the old query exactly.",
            ],
            &[
                "Is the colour scale readable for colour-blind people?",
                "The red-to-green scale is not: the middle values look the same to about one in twelve men. A scale from light to dark blue keeps the order readable for everyone.",
            ],
        ],
    ),
    (
        "pebble",
        &[
            &[
                "How long does the battery last with the new sleep mode?",
                "With the sensor waking every five minutes, the measured average is 41 microamps, which comes to about five weeks on one cell.",
                "The goal was a month, so that is enough.",
                "Yes, with a week of margin. The margin shrinks in the cold, so I would not promise more than a month.",
            ],
        ],
    ),
    (
        "sundial",
        &[
            &[
                "Why did the nightly job run twice on Sunday?",
                "The clocks changed that night. The scheduler stores times in local time, so 02:30 happened twice. Storing the next run in UTC and showing it in local time avoids that.",
                "Switch to UTC and write a test for the clock change.",
                "The next run is now stored in UTC, and a test runs the scheduler over both clock changes of the year.",
            ],
            &[
                "How many times should a failed job retry?",
                "Three times, waiting one, five and thirty minutes. Most failures here are a busy server, and those are gone within half an hour.",
            ],
        ],
    ),
    (
        "kiln",
        &[
            &[
                "Why does a clean build take forty minutes?",
                "The shaders are compiled again for every target, although they are the same for all of them. Caching them by content would save about half of the time.",
                "Then cache the shaders.",
                "With the shader cache a clean build takes 21 minutes, and a build after a small change takes three.",
            ],
            &[
                "Can the build machine share its cache with my laptop?",
                "Yes, if the cache is keyed by content and not by path. Your laptop would then fetch what the build machine already made instead of compiling it again.",
            ],
        ],
    ),
    (
        "salt",
        &[
            &[
                "Does chapter three move too slowly?",
                "The middle of chapter three spends four pages on the archive's inventory. The scene where Ada finds the salt map is the turning point, and it arrives late.",
                "Mark the places that slow it down. Don't rewrite anything.",
                "I marked three passages: the shelf list on page 41, the second weather paragraph, and the repeated walk to the mine. Each has a note on why it slows the chapter.",
            ],
            &[
                "Is it clear who the narrator is in the salt mine chapter?",
                "Not at first. The chapter opens without a name, and the first clue that it is Ada comes on the third page. Readers of earlier chapters may think it is her brother.",
                "Mara said the same thing.",
                "Then a name in the first paragraph would settle it; the rest of the chapter can stay as it is.",
            ],
            &[
                "What did Mara say about the ending?",
                "She liked the last scene in the archive but found the final letter too explanatory. She suggested ending on the moment Ada closes the drawer.",
            ],
        ],
    ),
    (
        "slowtools",
        &[
            &[
                "What is the main argument of the third Slow Tools essay?",
                "That a tool which makes you wait a little, like a fountain pen or a film camera, makes you choose more carefully. The essay argues that the delay is the feature, not a flaw.",
                "Is there a counter-argument I should answer?",
                "The strongest one is that slowness is a luxury for people with time. Answering it in one paragraph would make the essay fairer.",
            ],
        ],
    ),
    (
        "fieldnotes",
        &[
            &[
                "Which Field Notes issue had the most replies?",
                "The issue about the lost notebook, with 46 replies. Most readers wrote about their own lost notes, and several asked for a follow-up.",
                "Then the next issue is the follow-up.",
                "Good. Readers' stories could be quoted with their permission; I listed the six who explicitly said yes.",
            ],
            &[
                "How many subscribers did we lose after the price change?",
                "Twenty-three of 1,140 unsubscribed in the week after, about two per cent. That is close to a normal week, which loses about fifteen.",
            ],
        ],
    ),
    (
        "glasshouse",
        &[
            &[
                "Does the twist in Glasshouse work?",
                "It works because the greenhouse key is mentioned twice before the end. A reader who notices it feels clever; one who does not still finds the twist fair.",
            ],
        ],
    ),
    (
        "thesis",
        &[
            &[
                "What is the research question of chapter four?",
                "Whether people trust a memory system more when they can see where each remembered item came from. Chapter four tests it with interviews.",
                "How many interviews do I have now?",
                "Eight, all between 35 and 55 minutes long. Three people mentioned sources without being asked, which supports the question.",
            ],
            &[
                "Priya wants the method section shorter. What can go?",
                "The history of interview methods on pages 12 to 14 can go; it repeats what the sources say. The part on how you chose the people must stay, because Priya asked for it.",
            ],
        ],
    ),
    (
        "talk",
        &[
            &[
                "How long can the local-first talk be?",
                "Twenty-five minutes plus five for questions. At the pace of your last rehearsal that is about 3,200 words.",
                "The draft has 4,100 words.",
                "Then about 900 words have to go. The section on sync protocols is the longest and the least needed for this audience.",
            ],
        ],
    ),
    (
        "chapbook",
        &[
            &[
                "In what order should the chapbook poems go?",
                "From winter to summer works: the cold poems first, the harbour poems in the middle, and the garden poem last. It gives the small book a year to move through.",
            ],
        ],
    ),
    (
        "unifolio",
        &[
            &[
                "Why did usage-based pricing fail?",
                "Customers could not predict their bill. Two of the first ten asked for a fixed price before they would pay at all.",
                "So what limits the free plan now?",
                "History instead of projects: unlimited projects, but only 30 days of history. People who need more history are the ones who rely on it, and they pay.",
            ],
            &[
                "How many free users moved to the pro plan last month?",
                "Thirty-eight of about 1,600, a little over two per cent. Most of them moved in the week their history first reached the limit.",
            ],
        ],
    ),
    (
        "meridian",
        &[
            &[
                "Theo wants online pre-orders for the bakery. Is that a big job?",
                "Not with a simple form: pick the bread, pick the day, pay at pick-up. The hard part is the daily limit, so the bakery does not sell more loaves than it bakes.",
                "Theo bakes 60 sourdough loaves on Saturdays.",
                "Then the form stops taking Saturday orders at 40, so 20 stay for people who walk in.",
            ],
        ],
    ),
    (
        "vela",
        &[
            &[
                "What did Jonas ask for in the Vela meeting?",
                "A portfolio page per film, with the trailer first and the credits below. He also wants the contact form to go to two addresses.",
                "What did we quote?",
                "Four days of work at the day rate, with the contact form included. Jonas said he needs the board's yes before he can sign.",
            ],
        ],
    ),
    (
        "grant",
        &[
            &[
                "Which grant track fits the project?",
                "The open-source track: it accepts single founders, and the deadline is in six weeks. The innovation track was closed to sole founders.",
                "What does the application need?",
                "A two-page plan, a budget, and one letter of support. Luca offered to write the letter.",
            ],
        ],
    ),
    (
        "northlight",
        &[
            &[
                "What did Luca propose for Northlight?",
                "A shared pilot of three months: Northlight's team uses the tool, we fix what blocks them, and nobody pays until the pilot ends.",
                "What do we risk?",
                "About twelve days of work that might not lead to a contract. In return we get a real team using it every day.",
            ],
        ],
    ),
    (
        "contractor",
        &[
            &[
                "What did Sam say about the timeline?",
                "Sam can start on the 12th and needs three weeks for the kitchen, if the cabinets arrive in time.",
                "What if the cabinets are late?",
                "Then Sam does the electrics first and the cabinets last; that keeps the three weeks, but the kitchen cannot be used in the second week.",
            ],
        ],
    ),
    (
        "kitchen",
        &[
            &[
                "How much space is there between the counter and the window?",
                "Ninety-two centimetres from the counter edge to the window sill, measured twice. A standard upper cabinet of 70 centimetres fits with room for the light.",
            ],
            &[
                "Which worktop did we choose in the end?",
                "Oiled oak, 40 millimetres thick. Stone was the other option, but it would have added 2,300 CHF and a two-week wait.",
            ],
        ],
    ),
    (
        "garden",
        &[
            &[
                "Where should the tomatoes go this year?",
                "In the bed along the south wall: it gets about seven hours of sun, and the wall keeps the nights warmer. Last year's bed by the hedge got too little light.",
            ],
            &[
                "Does the rain barrel catch enough water from the shed roof?",
                "The roof is about six square metres, so one centimetre of rain fills 60 litres. Two barrels would hold a normal week's rain in spring.",
            ],
        ],
    ),
    (
        "moving",
        &[
            &[
                "What do I still need to do before moving to Winterthur?",
                "Register at the new commune within 14 days, change the address with the bank and the health insurance, and end the parking permit in Zürich.",
                "And the internet?",
                "The provider needs two weeks' notice. If you order this week, the line works on the day you move.",
            ],
        ],
    ),
    (
        "bike",
        &[
            &[
                "Why does the chain skip in the small gears?",
                "Most likely the chain is worn: at 0.75 per cent stretch it no longer sits on the small cogs. A chain checker costs a few francs and tells you in a second.",
            ],
        ],
    ),
    (
        "bookshelf",
        &[
            &[
                "How thick do the shelves need to be for a 90 centimetre span?",
                "For books, 25 millimetre pine sags visibly over 90 centimetres. Either use 30 millimetres or add a support in the middle.",
            ],
        ],
    ),
    (
        "knee",
        &[
            &[
                "Which exercises did Dr. Weiss give me for the knee?",
                "Three: slow step-downs from a low step, wall sits of 30 seconds, and straight-leg raises. Each one three times a day, ten repetitions.",
                "The step-downs still hurt.",
                "Dr. Weiss said pain up to three out of ten is fine during the exercise, as long as it is gone the next morning.",
            ],
        ],
    ),
    (
        "sleep",
        &[
            &[
                "Did the earlier bedtime change anything?",
                "Over three weeks the sleep score went from 71 to 78 on average. The biggest change was fewer wake-ups after 4 am.",
                "Keep the earlier bedtime, then.",
                "Yes. The data says it is the one change that helped; the evening walk made no measurable difference.",
            ],
        ],
    ),
    (
        "allergy",
        &[
            &[
                "When does the birch pollen season usually start here?",
                "Around the end of March, earlier after a warm February. The doctor's advice was to start the nasal spray two weeks before.",
            ],
        ],
    ),
    (
        "running",
        &[
            &[
                "How fast should the long run be?",
                "Slow enough to talk in full sentences, about one minute per kilometre slower than race pace. For you that is around 6:30 per kilometre.",
            ],
            &[
                "Is three runs a week enough for a half marathon?",
                "Yes, if one of them is long and one has some faster parts. The third can be an easy run, and the knee likes the rest days.",
            ],
        ],
    ),
    (
        "eyes",
        &[
            &[
                "What did the eye doctor say at the follow-up?",
                "The pressure is normal again, 15 on both sides. The next check is in a year unless the headaches come back.",
            ],
        ],
    ),
    (
        "tax",
        &[
            &[
                "Which documents does Ines need for the tax return?",
                "The salary statement, the freelance invoices of the year, the pillar 3a certificate and the health costs above the threshold. She wants them by the end of March.",
            ],
            &[
                "How much did I earn freelance last year?",
                "Twenty-four invoices, 31,800 CHF in total. Vela and Meridian together were about half of it.",
            ],
        ],
    ),
    (
        "budget",
        &[
            &[
                "Where did most of the money go in October?",
                "Rent first, then the move: boxes, the van and two nights of help came to 1,240 CHF. Without the move, October would have been an ordinary month.",
            ],
        ],
    ),
    (
        "pension",
        &[
            &[
                "Should I pay into pillar 3a this year?",
                "If the freelance income stays as it is, paying the maximum lowers the tax bill by roughly a quarter of the amount. Ines can confirm the exact figure.",
            ],
        ],
    ),
    (
        "invoicing",
        &[
            &[
                "Which invoices are still unpaid?",
                "Two: Meridian's invoice for the order form, 1,600 CHF, ten days overdue, and Vela's first instalment, due next Friday.",
                "Send Theo a friendly reminder.",
                "I drafted a short reminder to Theo with the invoice number and the bank details, ready for you to send.",
            ],
        ],
    ),
    (
        "cv",
        &[
            &[
                "Is the CV too long?",
                "It has three pages; two are enough. The jobs before 2015 can shrink to one line each, and the hobbies section can go.",
            ],
        ],
    ),
    (
        "portfolio",
        &[
            &[
                "Which projects should the portfolio show first?",
                "Atlas and Tidepool: both are live, both show your own decisions, and both have numbers you can name. The older client sites can sit lower on the page.",
            ],
        ],
    ),
    (
        "arcfield",
        &[
            &[
                "What does Arcfield want in the cover letter?",
                "Why their product, and one example of a hard decision you made. The Atlas switch from wall time to vector clocks would be a good example.",
            ],
        ],
    ),
    (
        "linkedin",
        &[
            &[
                "What should the LinkedIn headline say?",
                "What you do and for whom, in one line: independent developer of local-first software, writer of the Field Notes newsletter.",
            ],
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_project_line_is_a_whole_sentence() {
        for (_, ds) in TALKS.iter().chain(std::iter::once(&("generic", GENERIC))) {
            for d in *ds {
                assert_ne!(d.len(), 0);
                for line in *d {
                    let first = line.chars().next().unwrap();
                    assert!(first.is_uppercase() || first.is_ascii_digit(), "{line}");
                    assert!(
                        line.ends_with('.') || line.ends_with('?') || line.ends_with('"'),
                        "{line}"
                    );
                    assert!(!line.contains('{'), "template left: {line}");
                }
            }
        }
    }

    #[test]
    fn threads_belong_to_known_projects_and_come_in_order() {
        for t in THREADS {
            assert!(t.first_day < t.later_day, "{}", t.first);
            assert!(matches!(t.kind, "answered" | "changed"));
            assert!(
                crate::world::PROJECTS.iter().any(|p| p.key == t.project),
                "{}",
                t.project
            );
        }
    }
}
