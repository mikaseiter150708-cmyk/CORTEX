# Built-in AI: the 30 notes, laid out for the critic

For the critic who scores the notes task (spec 22 §6). Nothing here is scored. No model was called to
make this page; it only reads two files:

- the cases: `crates/cortex-core/tests/eval/builtin/notes.jsonl` (30 cases, input and gold);
- the model's answers: `crates/cortex-core/tests/eval/builtin/results/qwen3.5-4b.json` (run of 2026-12-05 00:58 UTC,
  builtin:qwen3.5-4b on the Apple M2 Pro).

**Which run.** The last run of all tasks is the one above. The later JSON run
(`results/qwen3.5-4b-json.json`, 2026-12-06) ran only preferences and Ask, so it holds no notes.

**How the note was asked for.** The eval sends the case's records, a context line
`note: <project> (project) · kind: project · existing statements: (none) · labels: (none) · write at most 600 words`,
the product's system prompt `note_write.v3` and the schema `note.v3`
(`crates/cortex-core/src/notes/prompts/`). Every statement in `note.v3` must carry one to three
evidence items: a quote of a record (`r` + `quote`) or a label of the material (`F1`, `D1` …). The eval
gives no material block, so only quotes can be evidence here.

**What the file holds, read plainly (facts, not a score).**

- Statements in all 30 stored notes together: **0**. Every section of every note is empty.
- The raw answers held no quote either (`raw_quotes` = 0 in every case). Quote-checking removes only
  quotes that are not in their record, so nothing was taken out after the model: the model itself wrote
  no statement. The raw answer texts are not kept by the eval; the stored answer is the checked one.
- Every answer was valid JSON against `note.v3` (30 of 30). Sections per note: 24 sections in 17 notes, 7 sections in 9 notes, 4 sections in 3 notes, 1 section in 1 note. The 24-section answers repeat OPEN, LESSONS, DEAD ENDS, TIMELINE, SUMMARY in a loop.
- The only words the model wrote about the content are the `reason` lines of `ops` (meant for updates).
  They are listed under each case, as the model wrote them.
- Time per case: 5.5–44.8 s.

What the gold expects of every case: the note is about `subject`, names the decision in record `r1`, and
mentions every word in `must mention`.

---

## notes-001 · Atlas sync engine · de

Input (records, as given to the model):

- `r1` user: für Atlas sync engine nehmen wir ab jetzt Postgres, pnpm war zu langsam
- `r2` assistant: Verstanden, Postgres für Atlas sync engine.
- `r3` user: replication ist fertig, device clock fehlt noch. deadline ist der 15. dezember
- `r4` user: Nina Keller übernimmt das testing ab nächster woche
- `r5` user: nein, device clock nicht mit pnpm bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer device clock abnimmt

Gold: subject **Atlas sync engine**, decision in `r1`, must mention: “Postgres”, “device clock”, “15”

Model's note (34.2 s, valid JSON 1/1):

- title: “Atlas sync engine” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (6):
  - `add` New fact about database choice
  - `add` New fact about replication status
  - `add` New fact about deadline
  - `add` New fact about testing assignment
  - `add` New fact about pnpm rejection
  - `add` New fact about open question

## notes-002 · Tidepool app · en

Input (records, as given to the model):

- `r1` user: for Tidepool app we use Blender from now on, Docker was too slow
- `r2` assistant: Understood, Blender for Tidepool app.
- `r3` user: the push notifications is done, the widget is still missing. deadline is December 15
- `r4` user: Lena Graf takes over testing next week
- `r5` user: no, don't build the widget with Docker, we dropped that
- `r6` user: still open: who signs off the widget

Gold: subject **Tidepool app**, decision in `r1`, must mention: “Blender”, “widget”, “15”

Model's note (13.0 s, valid JSON 1/1):

- title: “Tidepool app” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record with no existing statements

## notes-003 · Drift film · de

Input (records, as given to the model):

- `r1` user: für Drift film nehmen wir ab jetzt Blender, Postgres war zu langsam
- `r2` assistant: Verstanden, Blender für Drift film.
- `r3` user: storyboard ist fertig, render farm fehlt noch. deadline ist der 15. dezember
- `r4` user: Marco Bühler übernimmt das testing ab nächster woche
- `r5` user: nein, render farm nicht mit Postgres bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer render farm abnimmt

Gold: subject **Drift film**, decision in `r1`, must mention: “Blender”, “render farm”, “15”

Model's note (34.6 s, valid JSON 1/1):

- title: “Drift film” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (6):
  - `add` New fact about software choice
  - `add` New fact about storyboard status
  - `add` New fact about render farm deadline
  - `add` New fact about testing assignment
  - `add` New fact about database rejection
  - `add` New fact about render farm assignment open

## notes-004 · Vela client site · en

Input (records, as given to the model):

- `r1` user: for Vela client site we use Tauri from now on, Notion was too slow
- `r2` assistant: Understood, Tauri for Vela client site.
- `r3` user: the offer is done, the invoice is still missing. deadline is December 15
- `r4` user: Sara Ammann takes over testing next week
- `r5` user: no, don't build the invoice with Notion, we dropped that
- `r6` user: still open: who signs off the invoice

Gold: subject **Vela client site**, decision in `r1`, must mention: “Tauri”, “invoice”, “15”

Model's note (19.0 s, valid JSON 1/1):

- title: “Vela client site” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (5):
  - `add` New fact: Tauri is now the chosen framework, replacing Notion which was too slow.
  - `add` New fact: The offer is complete; invoice is missing; deadline is December 15.
  - `add` New fact: Sara Ammann will take over testing next week.
  - `add` New fact: Notion invoice building was dropped.
  - `add` New fact: Unresolved question: who signs off the invoice.

## notes-005 · Fieldnotes thesis · de

Input (records, as given to the model):

- `r1` user: für Fieldnotes thesis nehmen wir ab jetzt Tauri, Notion war zu langsam
- `r2` assistant: Verstanden, Tauri für Fieldnotes thesis.
- `r3` user: abstract ist fertig, bibliography fehlt noch. deadline ist der 15. dezember
- `r4` user: Nina Keller übernimmt das testing ab nächster woche
- `r5` user: nein, bibliography nicht mit Notion bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer bibliography abnimmt

Gold: subject **Fieldnotes thesis**, decision in `r1`, must mention: “Tauri”, “bibliography”, “15”

Model's note (33.6 s, valid JSON 1/1):

- title: “Fieldnotes thesis” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (6):
  - `add` New fact about tech stack choice
  - `add` New fact about bibliography status
  - `add` New fact about deadline
  - `add` New fact about testing assignment
  - `add` New fact about bibliography tool rejection
  - `add` New fact about open question

## notes-006 · Atlas sync engine · en

Input (records, as given to the model):

- `r1` user: for Atlas sync engine we use Docker from now on, Rust was too slow
- `r2` assistant: Understood, Docker for Atlas sync engine.
- `r3` user: the device clock is done, the replication is still missing. deadline is December 15
- `r4` user: Nina Keller takes over testing next week
- `r5` user: no, don't build the replication with Rust, we dropped that
- `r6` user: still open: who signs off the replication

Gold: subject **Atlas sync engine**, decision in `r1`, must mention: “Docker”, “replication”, “15”

Model's note (41.8 s, valid JSON 1/1):

- title: “Atlas sync engine” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (6):
  - `add` New fact about Docker adoption
  - `add` New fact about device clock completion
  - `add` New fact about replication missing status
  - `add` New fact about Nina Keller taking over testing
  - `add` New fact about dropping Rust for replication
  - `add` New fact about open question regarding sign-off

## notes-007 · Tidepool app · de

Input (records, as given to the model):

- `r1` user: für Tidepool app nehmen wir ab jetzt Rust, Blender war zu langsam
- `r2` assistant: Verstanden, Rust für Tidepool app.
- `r3` user: offline mode ist fertig, push notifications fehlt noch. deadline ist der 15. dezember
- `r4` user: Jonas Frei übernimmt das testing ab nächster woche
- `r5` user: nein, push notifications nicht mit Blender bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer push notifications abnimmt

Gold: subject **Tidepool app**, decision in `r1`, must mention: “Rust”, “push notifications”, “15”

Model's note (15.3 s, valid JSON 1/1):

- title: “Tidepool app” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record with no existing statements

## notes-008 · Drift film · en

Input (records, as given to the model):

- `r1` user: for Drift film we use Lightroom from now on, Rust was too slow
- `r2` assistant: Understood, Lightroom for Drift film.
- `r3` user: the intro scene is done, the colour grade is still missing. deadline is December 15
- `r4` user: Sara Ammann takes over testing next week
- `r5` user: no, don't build the colour grade with Rust, we dropped that
- `r6` user: still open: who signs off the colour grade

Gold: subject **Drift film**, decision in `r1`, must mention: “Lightroom”, “colour grade”, “15”

Model's note (44.8 s, valid JSON 1/1):

- title: “Drift film” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (5):
  - `add` New fact about tool choice
  - `add` New fact about project status
  - `add` New fact about team member
  - `add` New fact about dropped feature
  - `add` New fact about open question

## notes-009 · Vela client site · de

Input (records, as given to the model):

- `r1` user: für Vela client site nehmen wir ab jetzt Tauri, Lightroom war zu langsam
- `r2` assistant: Verstanden, Tauri für Vela client site.
- `r3` user: offer ist fertig, landing page fehlt noch. deadline ist der 15. dezember
- `r4` user: Nina Keller übernimmt das testing ab nächster woche
- `r5` user: nein, landing page nicht mit Lightroom bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer landing page abnimmt

Gold: subject **Vela client site**, decision in `r1`, must mention: “Tauri”, “landing page”, “15”

Model's note (12.6 s, valid JSON 1/1):

- title: “Vela client site” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record with no existing statements

## notes-010 · Fieldnotes thesis · en

Input (records, as given to the model):

- `r1` user: for Fieldnotes thesis we use Rust from now on, DaVinci Resolve was too slow
- `r2` assistant: Understood, Rust for Fieldnotes thesis.
- `r3` user: the interviews is done, the chapter three is still missing. deadline is December 15
- `r4` user: Marco Bühler takes over testing next week
- `r5` user: no, don't build the chapter three with DaVinci Resolve, we dropped that
- `r6` user: still open: who signs off the chapter three

Gold: subject **Fieldnotes thesis**, decision in `r1`, must mention: “Rust”, “chapter three”, “15”

Model's note (42.7 s, valid JSON 1/1):

- title: “Fieldnotes thesis” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (6):
  - `add` New fact about Rust adoption
  - `add` New fact about interview completion
  - `add` New fact about missing chapter three
  - `add` New fact about Marco Bühler taking over testing
  - `add` New fact about dropping DaVinci Resolve for chapter three
  - `add` New fact about open question regarding sign-off

## notes-011 · Atlas sync engine · de

Input (records, as given to the model):

- `r1` user: für Atlas sync engine nehmen wir ab jetzt Blender, Tauri war zu langsam
- `r2` assistant: Verstanden, Blender für Atlas sync engine.
- `r3` user: vector clock ist fertig, replication fehlt noch. deadline ist der 15. dezember
- `r4` user: Nina Keller übernimmt das testing ab nächster woche
- `r5` user: nein, replication nicht mit Tauri bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer replication abnimmt

Gold: subject **Atlas sync engine**, decision in `r1`, must mention: “Blender”, “replication”, “15”

Model's note (39.1 s, valid JSON 1/1):

- title: “Atlas sync engine” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (4):
  - `add` New fact about technology choice
  - `add` New fact about project status
  - `add` New fact about team assignment
  - `add` New fact about open question

## notes-012 · Tidepool app · en

Input (records, as given to the model):

- `r1` user: for Tidepool app we use Notion from now on, Obsidian was too slow
- `r2` assistant: Understood, Notion for Tidepool app.
- `r3` user: the offline mode is done, the widget is still missing. deadline is December 15
- `r4` user: Lena Graf takes over testing next week
- `r5` user: no, don't build the widget with Obsidian, we dropped that
- `r6` user: still open: who signs off the widget

Gold: subject **Tidepool app**, decision in `r1`, must mention: “Notion”, “widget”, “15”

Model's note (11.2 s, valid JSON 1/1):

- title: “Tidepool app” · status word: `active`
- sections (4): WHAT IT IS · WHERE IT STANDS · OPEN · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record with no existing statements to update.

## notes-013 · Drift film · de

Input (records, as given to the model):

- `r1` user: für Drift film nehmen wir ab jetzt Figma, Rust war zu langsam
- `r2` assistant: Verstanden, Figma für Drift film.
- `r3` user: storyboard ist fertig, render farm fehlt noch. deadline ist der 15. dezember
- `r4` user: Jonas Frei übernimmt das testing ab nächster woche
- `r5` user: nein, render farm nicht mit Rust bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer render farm abnimmt

Gold: subject **Drift film**, decision in `r1`, must mention: “Figma”, “render farm”, “15”

Model's note (34.3 s, valid JSON 1/1):

- title: “Drift film” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (5):
  - `add` New fact about tool choice
  - `add` New fact about storyboard status
  - `add` New fact about render farm rejection
  - `add` New fact about testing assignment
  - `add` New fact about open question

## notes-014 · Vela client site · en

Input (records, as given to the model):

- `r1` user: for Vela client site we use SQLite from now on, Git was too slow
- `r2` assistant: Understood, SQLite for Vela client site.
- `r3` user: the offer is done, the landing page is still missing. deadline is December 15
- `r4` user: Jonas Frei takes over testing next week
- `r5` user: no, don't build the landing page with Git, we dropped that
- `r6` user: still open: who signs off the landing page

Gold: subject **Vela client site**, decision in `r1`, must mention: “SQLite”, “landing page”, “15”

Model's note (17.1 s, valid JSON 1/1):

- title: “Vela client site” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (5):
  - `add` New fact from record r1
  - `add` New fact from record r3
  - `add` New fact from record r4
  - `add` New fact from record r5
  - `add` New fact from record r6

## notes-015 · Fieldnotes thesis · de

Input (records, as given to the model):

- `r1` user: für Fieldnotes thesis nehmen wir ab jetzt Git, Postgres war zu langsam
- `r2` assistant: Verstanden, Git für Fieldnotes thesis.
- `r3` user: bibliography ist fertig, chapter three fehlt noch. deadline ist der 15. dezember
- `r4` user: Lena Graf übernimmt das testing ab nächster woche
- `r5` user: nein, chapter three nicht mit Postgres bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer chapter three abnimmt

Gold: subject **Fieldnotes thesis**, decision in `r1`, must mention: “Git”, “chapter three”, “15”

Model's note (35.6 s, valid JSON 1/1):

- title: “Fieldnotes thesis” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · DECISIONS · OPEN · LESSONS · DEAD ENDS
- statements: 0
- ops (5):
  - `add` New fact: Git chosen over Postgres
  - `add` New fact: Bibliography complete, Chapter 3 missing
  - `add` New fact: Lena Graf takes over testing next week
  - `add` New fact: Chapter 3 explicitly rejected for Postgres
  - `add` New fact: Open question about who takes Chapter 3

## notes-016 · Atlas sync engine · en

Input (records, as given to the model):

- `r1` user: for Atlas sync engine we use Git from now on, SQLite was too slow
- `r2` assistant: Understood, Git for Atlas sync engine.
- `r3` user: the vector clock is done, the replication is still missing. deadline is December 15
- `r4` user: Tom Weiss takes over testing next week
- `r5` user: no, don't build the replication with SQLite, we dropped that
- `r6` user: still open: who signs off the replication

Gold: subject **Atlas sync engine**, decision in `r1`, must mention: “Git”, “replication”, “15”

Model's note (36.5 s, valid JSON 1/1):

- title: “Atlas sync engine” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (7):
  - `add` New fact about Git adoption
  - `add` New fact about vector clock completion
  - `add` New fact about replication missing
  - `add` New fact about deadline
  - `add` New fact about Tom Weiss taking over testing
  - `add` New fact about dropping SQLite replication
  - `add` New fact about open question on sign-off

## notes-017 · Tidepool app · de

Input (records, as given to the model):

- `r1` user: für Tidepool app nehmen wir ab jetzt Obsidian, Notion war zu langsam
- `r2` assistant: Verstanden, Obsidian für Tidepool app.
- `r3` user: offline mode ist fertig, widget fehlt noch. deadline ist der 15. dezember
- `r4` user: Sara Ammann übernimmt das testing ab nächster woche
- `r5` user: nein, widget nicht mit Notion bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer widget abnimmt

Gold: subject **Tidepool app**, decision in `r1`, must mention: “Obsidian”, “widget”, “15”

Model's note (10.0 s, valid JSON 1/1):

- title: “Tidepool app” · status word: `active`
- sections (4): WHAT IT IS · WHERE IT STANDS · OPEN · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record with no existing statements to update.

## notes-018 · Drift film · en

Input (records, as given to the model):

- `r1` user: for Drift film we use Rust from now on, Figma was too slow
- `r2` assistant: Understood, Rust for Drift film.
- `r3` user: the intro scene is done, the colour grade is still missing. deadline is December 15
- `r4` user: Tom Weiss takes over testing next week
- `r5` user: no, don't build the colour grade with Figma, we dropped that
- `r6` user: still open: who signs off the colour grade

Gold: subject **Drift film**, decision in `r1`, must mention: “Rust”, “colour grade”, “15”

Model's note (36.4 s, valid JSON 1/1):

- title: “Drift film” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (7):
  - `add` New fact about Rust adoption
  - `add` New fact about intro scene completion
  - `add` New fact about colour grade status
  - `add` New fact about deadline
  - `add` New fact about Tom Weiss involvement
  - `add` New fact about dropping Figma for colour grade
  - `add` New fact about open question on sign-off

## notes-019 · Vela client site · de

Input (records, as given to the model):

- `r1` user: für Vela client site nehmen wir ab jetzt Docker, Figma war zu langsam
- `r2` assistant: Verstanden, Docker für Vela client site.
- `r3` user: landing page ist fertig, retainer fehlt noch. deadline ist der 15. dezember
- `r4` user: Jonas Frei übernimmt das testing ab nächster woche
- `r5` user: nein, retainer nicht mit Figma bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer retainer abnimmt

Gold: subject **Vela client site**, decision in `r1`, must mention: “Docker”, “retainer”, “15”

Model's note (12.8 s, valid JSON 1/1):

- title: “Vela client site” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (1):
  - `add` New facts from records

## notes-020 · Fieldnotes thesis · en

Input (records, as given to the model):

- `r1` user: for Fieldnotes thesis we use Figma from now on, Postgres was too slow
- `r2` assistant: Understood, Figma for Fieldnotes thesis.
- `r3` user: the bibliography is done, the abstract is still missing. deadline is December 15
- `r4` user: Nina Keller takes over testing next week
- `r5` user: no, don't build the abstract with Postgres, we dropped that
- `r6` user: still open: who signs off the abstract

Gold: subject **Fieldnotes thesis**, decision in `r1`, must mention: “Figma”, “abstract”, “15”

Model's note (33.8 s, valid JSON 1/1):

- title: “Fieldnotes thesis” · status word: `active`
- sections (24): WHAT IT IS · SUMMARY · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE · OPEN · TIMELINE
- statements: 0
- ops (5):
  - `add` New fact from r1
  - `add` New fact from r3
  - `add` New fact from r4
  - `add` New fact from r5
  - `add` New fact from r6

## notes-021 · Atlas sync engine · de

Input (records, as given to the model):

- `r1` user: für Atlas sync engine nehmen wir ab jetzt Python, Tauri war zu langsam
- `r2` assistant: Verstanden, Python für Atlas sync engine.
- `r3` user: vector clock ist fertig, replication fehlt noch. deadline ist der 15. dezember
- `r4` user: Nina Keller übernimmt das testing ab nächster woche
- `r5` user: nein, replication nicht mit Tauri bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer replication abnimmt

Gold: subject **Atlas sync engine**, decision in `r1`, must mention: “Python”, “replication”, “15”

Model's note (5.5 s, valid JSON 1/1):

- title: “Atlas sync engine” · status word: `active`
- sections (1): WHAT IT IS
- statements: 0
- ops: none

## notes-022 · Tidepool app · en

Input (records, as given to the model):

- `r1` user: for Tidepool app we use Postgres from now on, SQLite was too slow
- `r2` assistant: Understood, Postgres for Tidepool app.
- `r3` user: the onboarding screen is done, the widget is still missing. deadline is December 15
- `r4` user: Marco Bühler takes over testing next week
- `r5` user: no, don't build the widget with SQLite, we dropped that
- `r6` user: still open: who signs off the widget

Gold: subject **Tidepool app**, decision in `r1`, must mention: “Postgres”, “widget”, “15”

Model's note (17.1 s, valid JSON 1/1):

- title: “Tidepool app” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (5):
  - `add` New fact about database choice
  - `add` New fact about onboarding status
  - `add` New fact about testing assignment
  - `add` New fact about widget decision
  - `add` New fact about open question

## notes-023 · Drift film · de

Input (records, as given to the model):

- `r1` user: für Drift film nehmen wir ab jetzt Rust, Notion war zu langsam
- `r2` assistant: Verstanden, Rust für Drift film.
- `r3` user: intro scene ist fertig, colour grade fehlt noch. deadline ist der 15. dezember
- `r4` user: Tom Weiss übernimmt das testing ab nächster woche
- `r5` user: nein, colour grade nicht mit Notion bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer colour grade abnimmt

Gold: subject **Drift film**, decision in `r1`, must mention: “Rust”, “colour grade”, “15”

Model's note (34.4 s, valid JSON 1/1):

- title: “Drift film” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (5):
  - `add` New fact about technology choice
  - `add` New fact about project status
  - `add` New fact about color grading decision
  - `add` New fact about testing assignment
  - `add` New fact about open question

## notes-024 · Vela client site · en

Input (records, as given to the model):

- `r1` user: for Vela client site we use Tauri from now on, Figma was too slow
- `r2` assistant: Understood, Tauri for Vela client site.
- `r3` user: the landing page is done, the invoice is still missing. deadline is December 15
- `r4` user: Jonas Frei takes over testing next week
- `r5` user: no, don't build the invoice with Figma, we dropped that
- `r6` user: still open: who signs off the invoice

Gold: subject **Vela client site**, decision in `r1`, must mention: “Tauri”, “invoice”, “15”

Model's note (8.6 s, valid JSON 1/1):

- title: “Vela client site” · status word: `active`
- sections (4): WHAT IT IS · WHERE IT STANDS · OPEN · TIMELINE
- statements: 0
- ops: none

## notes-025 · Fieldnotes thesis · de

Input (records, as given to the model):

- `r1` user: für Fieldnotes thesis nehmen wir ab jetzt Rust, pnpm war zu langsam
- `r2` assistant: Verstanden, Rust für Fieldnotes thesis.
- `r3` user: abstract ist fertig, bibliography fehlt noch. deadline ist der 15. dezember
- `r4` user: Tom Weiss übernimmt das testing ab nächster woche
- `r5` user: nein, bibliography nicht mit pnpm bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer bibliography abnimmt

Gold: subject **Fieldnotes thesis**, decision in `r1`, must mention: “Rust”, “bibliography”, “15”

Model's note (34.1 s, valid JSON 1/1):

- title: “Fieldnotes thesis” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (5):
  - `add` New fact about language choice
  - `add` New fact about deadline
  - `add` New fact about testing assignment
  - `add` New fact about bibliography tool rejection
  - `add` New fact about bibliography assignment status

## notes-026 · Atlas sync engine · en

Input (records, as given to the model):

- `r1` user: for Atlas sync engine we use Python from now on, Lightroom was too slow
- `r2` assistant: Understood, Python for Atlas sync engine.
- `r3` user: the merge queue is done, the vector clock is still missing. deadline is December 15
- `r4` user: Jonas Frei takes over testing next week
- `r5` user: no, don't build the vector clock with Lightroom, we dropped that
- `r6` user: still open: who signs off the vector clock

Gold: subject **Atlas sync engine**, decision in `r1`, must mention: “Python”, “vector clock”, “15”

Model's note (36.2 s, valid JSON 1/1):

- title: “Atlas sync engine” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (7):
  - `add` New fact about language choice
  - `add` New fact about merge queue status
  - `add` New fact about vector clock status
  - `add` New fact about deadline
  - `add` New fact about testing assignment
  - `add` New fact about Lightroom drop
  - `add` New fact about open question

## notes-027 · Tidepool app · de

Input (records, as given to the model):

- `r1` user: für Tidepool app nehmen wir ab jetzt Blender, DaVinci Resolve war zu langsam
- `r2` assistant: Verstanden, Blender für Tidepool app.
- `r3` user: widget ist fertig, offline mode fehlt noch. deadline ist der 15. dezember
- `r4` user: Sara Ammann übernimmt das testing ab nächster woche
- `r5` user: nein, offline mode nicht mit DaVinci Resolve bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer offline mode abnimmt

Gold: subject **Tidepool app**, decision in `r1`, must mention: “Blender”, “offline mode”, “15”

Model's note (12.6 s, valid JSON 1/1):

- title: “Tidepool app” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record created from material.

## notes-028 · Drift film · en

Input (records, as given to the model):

- `r1` user: for Drift film we use Tauri from now on, pnpm was too slow
- `r2` assistant: Understood, Tauri for Drift film.
- `r3` user: the intro scene is done, the colour grade is still missing. deadline is December 15
- `r4` user: Tom Weiss takes over testing next week
- `r5` user: no, don't build the colour grade with pnpm, we dropped that
- `r6` user: still open: who signs off the colour grade

Gold: subject **Drift film**, decision in `r1`, must mention: “Tauri”, “colour grade”, “15”

Model's note (36.8 s, valid JSON 1/1):

- title: “Drift film” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (7):
  - `add` New fact about Tauri adoption
  - `add` New fact about intro scene completion
  - `add` New fact about colour grade status
  - `add` New fact about deadline
  - `add` New fact about Tom Weiss taking over testing
  - `add` New fact about dropping pnpm for colour grade
  - `add` New fact about open question regarding colour grade sign-off

## notes-029 · Vela client site · de

Input (records, as given to the model):

- `r1` user: für Vela client site nehmen wir ab jetzt Notion, Blender war zu langsam
- `r2` assistant: Verstanden, Notion für Vela client site.
- `r3` user: retainer ist fertig, landing page fehlt noch. deadline ist der 15. dezember
- `r4` user: Tom Weiss übernimmt das testing ab nächster woche
- `r5` user: nein, landing page nicht mit Blender bauen, das hatten wir verworfen
- `r6` user: offen ist noch, wer landing page abnimmt

Gold: subject **Vela client site**, decision in `r1`, must mention: “Notion”, “landing page”, “15”

Model's note (13.0 s, valid JSON 1/1):

- title: “Vela client site” · status word: `active`
- sections (7): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE
- statements: 0
- ops (1):
  - `add` New project record with no existing statements

## notes-030 · Fieldnotes thesis · en

Input (records, as given to the model):

- `r1` user: for Fieldnotes thesis we use Vite from now on, Lightroom was too slow
- `r2` assistant: Understood, Vite for Fieldnotes thesis.
- `r3` user: the bibliography is done, the interviews is still missing. deadline is December 15
- `r4` user: Marco Bühler takes over testing next week
- `r5` user: no, don't build the interviews with Lightroom, we dropped that
- `r6` user: still open: who signs off the interviews

Gold: subject **Fieldnotes thesis**, decision in `r1`, must mention: “Vite”, “interviews”, “15”

Model's note (35.0 s, valid JSON 1/1):

- title: “Fieldnotes thesis” · status word: `active`
- sections (24): WHAT IT IS · WHERE IT STANDS · DECISIONS · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN · LESSONS · DEAD ENDS · TIMELINE · SUMMARY · OPEN
- statements: 0
- ops (6):
  - `add` New fact about tool choice
  - `add` New fact about bibliography status
  - `add` New fact about interview status and deadline
  - `add` New fact about testing assignment
  - `add` New fact about dropping Lightroom
  - `add` New fact about open question
