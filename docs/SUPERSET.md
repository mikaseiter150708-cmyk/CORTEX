# Superset functions — why better, the same task side by side, where CORTEX is still worse

Spec 01 P14 and 02 §0.2 rules 5–6: before a superset function is built, three sentences say why it is
better than the tool people use for it; at the phase-8/9 acceptance the same task is done in the original
tool and in CORTEX, and what CORTEX does worse is listed honestly. This file holds the functions built so
far: Canvas board, Collections & types, Outliner (branch `p8/canvas`) and Studio, Research, Reader with
the Daily Review (branch `p8/reader`), both 2026-12-06, and — since the phase-8 rework (round 1,
2026-12-06, D-081) — Learn and Notebooks. A side-by-side with the real Anki and NotebookLM is the owner's
part (critic b1, b2).

**About the comparison.** The originals (Obsidian Canvas, Heptabase, Notion, Tana, Capacities, Logseq,
Roam) could not be run here: no network, no installs. Their side is described from the spec's
"Funktionsbild" (02 §1) and what their users know of them — not from screenshots taken on this Mac. The
CORTEX side are screenshots of the real app on an invented demo record (`crates/cortex-core/tests/
superset_seed.rs`, made with `scripts/superset_demo.mjs shots`). A side-by-side with real screenshots of
the originals is left for the owner, who can run them.

---

## Canvas board (02 §3)

**Why better (three sentences).** Cards on a CORTEX board are live windows on the record: a note changed
anywhere shows its new words on every board at once, and a forgotten entry becomes a dated tombstone
instead of a broken card. An arrow between two objects is a typed link in the memory (`relates_to`,
`contradicts`, `caused` …) that every AI reading the record sees, not a line in one file. And a board can
be laid out from a question — everything about a project, in phases where work paused — as a preview with
evidence that the person keeps, trims or discards, undone with one click.

**Same task:** "Lay out everything about the project *Atlas sync engine* on a board, by phase, and mark
which ideas contradict each other."

| Step | Obsidian Canvas / Heptabase (from 02 §1.1) | CORTEX |
|---|---|---|
| Collect | Drag each note onto the board by hand (Heptabase: from the card library); nothing groups by time | `Fill from question…` → at most 60 cards in phases from everything found, as a preview, each wording once, "Laid out by rules — no model ran" without a model ![](screenshots/phase8/canvas/fill-preview.png) |
| Keep | — | `Keep all` / `Keep selected` / `Discard`; banner `Laid out by rules: 51 cards in 5 phases · Undo` ("Your AI laid out …" only when a model did) ![](screenshots/phase8/canvas/fill-kept-banner.png) |
| Relate | Draw an arrow and type a label; the label means nothing outside the file | Draw from a card's edge → `Linked`; click the label → link type ![](screenshots/phase8/canvas/arrow-types.png) |
| Same notes elsewhere | Obsidian: file cards show the file; Heptabase: the same card on several whiteboards | Same note on several boards, always its current version ![](screenshots/phase8/canvas/board.png) |
| Open the file elsewhere | Native format | The same open `.canvas` file; CORTEX keeps unknown fields; a broken file opens with line and column ![](screenshots/phase8/canvas/damaged.png) |
| Large boards | Obsidian slows with thousands of cards | 5,000 cards: elements up close, rectangles below 0.4×, no dropped frame in 660 frames of pan and zoom (headless Chrome, `superset_demo.mjs perf`) ![](screenshots/phase8/canvas/five-thousand-outline-view.png) |

**Where CORTEX is still worse**
- No model is wired: "Fill from question" finds the project by its name in the question (else a word
  search) and splits phases by pauses only; it cannot answer "everything about pricing *decisions*"
  as a model would, and the phase names are dates, not topics.
- No real file-system watcher: a change made in Obsidian shows within 2 s while the board is open
  (the app looks at the file's hash), not at once, and not on closed boards.
- No freehand drawing, no colours from a picker (colours of other apps are kept and shown only as a
  number), no Markdown rendering inside text cards, no images or PDF pages rendered on file cards yet
  (PDF cards with Reader highlights wait for the Reader, 02 §8).
- Dragging from search results, the detail column or the particle canvas onto the board takes the
  dropped ids; there is no drag source in those views yet, so in practice cards come from `Card`
  (note search), `Text`, `Fill`, or pasted ids.
- One board at a time; no minimap; no snapping or alignment guides; arrows are straight lines.
- Selection by box (marquee) is missing: shift-click adds cards one by one.
- A layout conflict keeps the other version as a file and asks in the Inbox; it does not merge the two.

---

## Collections & types (02 §4)

**Why better (three sentences).** A collection fills itself from the person's own record: the job reads
the entries that mention each book, person or film and proposes values with the quoted sentence, sets
only what it is sure of and asks about the rest, and never touches a value the person set. Every value is
dated and sealed: when a role changes the old one is closed, the history is one click away, and each
value the person set is an entry in the ledger. Types are there from the start (twelve standard ones),
can be extended and templated, and the same entities are notes with frontmatter that Obsidian can edit.

**Same task:** "Which books by Ursula K. Le Guin am I reading and rate 4 or more, and what is the
status of everything else?"

| Step | Notion database / Tana supertags / Capacities (from 02 §1.1) | CORTEX |
|---|---|---|
| Set up | Make a database, add properties by hand (Tana: a supertag with fields) | The type Book exists with author, status, started, finished, rating, highlights, ISBN ![](screenshots/phase8/collections/table.png) |
| Fill | Type every value by hand (or ask the AI block to fill a column, sent to the cloud) | `Fill from record`: values with evidence, ≥ 0.8 set, 0.6–0.8 a grey ghost `✦ ?` with its source to accept (↩) or reject (⌫) ![](screenshots/phase8/collections/suggestions.png) |
| Ask | Filter UI with nested conditions | `status:reading rating>=4 author:"Ursula"` ![](screenshots/phase8/collections/filter.png) |
| Views | Table, Board, Calendar, Timeline, Gallery, List | Table, Board, Calendar, Gallery, List (Timeline is Answers → Lifelines) ![](screenshots/phase8/collections/board.png) ![](screenshots/phase8/collections/calendar.png) |
| History | Page history (who changed the page) | Per value, bi-temporal: `Designer · from 2026-02-09 · to 2026-10-27` ![](screenshots/phase8/collections/history.png) |
| Relations | Relation + rollup + formulas | `entity_ref` + rollups count/sum/min/max/latest; no formulas (by choice, 02 §1.1) |

**Where CORTEX is still worse**
- The fill job uses rules, not a model: it finds `Status: reading`, `Dune by Frank Herbert`,
  `5/5`, a URL, an ISO date or `year 1969` in a sentence that names the entity, and nothing it would
  need to understand. It also needs entities with mentions — entity extraction is the job of phase 3;
  a type proposal from the record ("23 entities look like recipes …", 02 §4.4 rule 3) is not built.
- No formulas, no Timeline view (by the spec's choice), no grouping UI beyond the Board and List views,
  no column resizing or reordering by dragging, no per-view hidden columns.
- Editing is one cell at a time (double-click or Enter); no fill-down, no paste of a block of cells.
- The Gallery draws a particle miniature; pictures of `file` fields are named but not shown yet.
- The Calendar shows months only (no week view) and cannot drag an item to another day.
- Task, Meeting and Article fields mirror their own lists, which arrive in phase 9; until then those
  fields are read-only. The Idea status is not mirrored from Directions yet.
- Multi-user sharing, comments and permissions per database do not exist (CORTEX is personal, 02 §1.1).

---

## Outliner (02 §5)

**Why better (three sentences).** Every block has a stable address like in Logseq or Roam, and at the
same time is a dated, sealed entry: a reference to a block never breaks, because every version is kept and
an embed says `edited 6 Dec · v2` with the older version one call away. Typing does not flood the record:
a block is written after 2 s of quiet, when the cursor leaves it or when the note closes, and the same
words again write nothing. The note stays a plain Markdown file in both modes — blocks are a nested list
with Obsidian's `^blk-…` ids and references become `[[Note#^blk-…]]`, so Obsidian opens it unchanged.

**Same task:** "Plan the launch as an outline, and refer to the wire-format decision from the release
checklist so it always shows the current wording."

| Step | Logseq / Roam / Tana (from 02 §1.1) | CORTEX |
|---|---|---|
| Write | Blocks, Tab/⇧Tab, fold | `Write | Outline` (⌘⇧O) on the same note; Tab, ⌘↑/⌘↓, ⌘. ![](screenshots/phase8/outline/outline.png) |
| Refer / embed | `((uuid))`, `{{embed ((uuid))}}` | `((` search → `((blk_…))`, `!((` embed; embed shows the current version and when it changed ![](screenshots/phase8/outline/embed-and-reference.png) |
| File | Logseq: Markdown with `id::` properties; Roam: in the cloud | Markdown list with ` ^blk-…`, readable by Obsidian ![](screenshots/phase8/outline/same-note-as-markdown.png) |
| History of a block | Logseq: git; Roam: none per block | Every version sealed, `get_block(id, version)` |

**Where CORTEX is still worse**
- Blocks are text fields: no rich text, no Markdown preview while editing, no inline images.
- No multi-block selection (select several blocks, move or indent them together), no drag-and-drop of
  blocks, no zoom into a block as its own page.
- References show the referenced words *under* the block, not inline in the sentence; there is no
  backlink panel per block (the dot's double ring and its count only).
- No queries as blocks (Logseq `{{query}}`, Tana live searches), no properties on blocks, no supertags
  on single blocks (types live on entities, 02 §4).
- Logseq `id::` uuids are not converted on import (only ids already in the `blk_` form are kept); a
  Logseq or Roam import is the importers' work (02 §1.1, phase 8 "Importer für alle Vergleichs-Tools").
- An outline note edited in Obsidian is read back as a document version; its blocks are not matched
  again by id until it is switched to outline mode afresh.

---

**Studio, Research, Reader (branch `p8/reader`).** Per function: three sentences on why CORTEX is better, the same task done in CORTEX with its screenshots, the original tool described **only from the spec's "Funktionsbild"** (02 §1; nobody here ran the other tool, there was no network), and an honest list of where CORTEX is still worse. Screenshots are of an invented record (`crates/cortex-core/examples/seed_p8_reader.rs`: the person "Noor" and her app "Fieldbook"; web pages are invented fixtures on `.example` domains).

## Learn (spec/15 Part A) — against Anki

**Why better.** The cards come from the person's own record — lessons, decisions, highlights, notes — as
proposals with their evidence quote, so the deck grows from what was actually said instead of from typing.
The same FSRS scheduler as Anki runs on the Mac, and what is about to be forgotten shows as colour in the
brain, next to the conversations it came from. Anki's own files go in and out (`.apkg`, `.colpkg`, CSV,
the AnkiConnect API), so nothing is locked in.

**The same task:** "import my Anki deck, review today's cards, and turn three of my decisions into new
cards." CORTEX side: `docs/screenshots/phase8/learn/` (decks, review, proposals, statistics, options) and
`docs/videos/phase8/learn.mp4`. Anki side: described from the spec (no Anki on this Mac).

**Where CORTEX is still worse** (state of the phase-8 critic; agent L's rework round works on the Learn
lines and updates this list)
- `collection.anki21b`, today's default Anki export, was refused at the critic's time (L3); it is read now, proven by a package the test builds, not yet by a file Anki exported (owner's test 2).
- Formulas (KaTeX) and code highlighting on cards are missing; formulas show as text.
- No add-ons, no sync service, no mobile app; Anki has AnkiWeb and AnkiMobile/AnkiDroid.
- Card proposals from the old template record broke the spec's own quality rules (L6, L8); the demo record
  is now hand-written dialogue (N13), the proposals still have to prove themselves on it.
- Export into a real Anki (spec 15 test 2) was never tried here: the owner's step.

---

## Notebooks (spec/15 Part B) — against NotebookLM

**Why better.** A notebook is a view on the own record — conversations, notes and lessons stay where they
are, a switch decides what is read, and a forgotten or hidden entry leaves every answer at once. Every
answer, quiz question, mind-map node and spoken line carries a footnote on the source's own words; a model
statement whose quote is not in the source is dropped and counted. It works without any model (laid out by
rules, and it says so), with the built-in model on the Mac, and nothing leaves the Mac — the spoken overview
is read by the Mac's own voice.

**The same task:** "a notebook about the Atlas sync engine from six conversations: why is the replication
test slow, a quiz, a mind map, what is still open, where two conversations disagree, and a spoken overview
I can interrupt." Made on the demo record (`demo/src/talk.rs`) with the built-in model in a **test build**
(D-081): `docs/screenshots/phase8/notebooks/` and `docs/videos/phase8/notebooks.mp4`.

| | NotebookLM (Funktionsbild) | CORTEX |
|---|---|---|
| Sources | uploaded files, pages, videos | conversations, notes, lessons of the record, each with its switch and date (`chat-footnotes.png`) |
| Chat | written answer with citations | written answer by the built-in model with footnote chips on verbatim sentences (`chat-footnotes.png`, `evidence.png`); without a model: quotes, and it says "No AI" |
| Not in the sources | says so | says so (`not-answered.png`) |
| Quiz | multiple choice | four options, the answer's source, verdicts in words, empty answers "Not answered" (`quiz.png`) |
| Mind map | topic map | topics named by the model, each node asks its question in the chat (`mindmap.png`) |
| What is missing / Compare | – (newer versions have similar) | open questions with why they are open, web research only after a yes (`what-is-missing.png`); a real changed view between two conversations (`compare.png`) |
| Audio overview | two natural hosts, interrupt and ask | script by the model, read by the Mac's voice, player and transcript side by side, interrupt at a line (`audio-player.png`, `audio-script.png`) |

**Where CORTEX is still worse**
- The voice is the macOS system voice, pitched down for the second host: understandable, but far from
  NotebookLM's natural two-host conversation. An own ElevenLabs key is not wired.
- The built-in 4-billion-parameter model writes plainer and shorter than NotebookLM's large model; a call
  takes 15–60 s on a busy Mac and waits when memory is short. A cloud model is not wired into the service.
- The model path was shown only in a test build (the person's switch to the model needs the signed app and
  Touch ID, which this Mac's builds do not have).
- Briefing, study guide, FAQ, timeline and slides are still laid out by rules (they say so).
- No PDF, web page or YouTube sources (web sources wait for the Reader); the share page exists as a folder
  but was not shown.
- The mind map is SVG, not the particle look the spec names (critic b9, the owner's call).

---

## Studio (02 §6) — against NotebookLM's studio

**Why better.** The source is the whole own record — conversations, notes, decisions, highlights — picked
by a search, a space, a period or a hand-picked list, not a handful of uploaded files. Every line of every
output carries a footnote on verbatim words, a model's statement without a valid source is dropped and
counted, and a forgotten source turns into a tombstone instead of a silent gap. Cards go into Learn's real
scheduler instead of a one-off quiz, and everything runs on the Mac without a model.

**The same task:** "a one-page report, a slide outline and a mind map about everything I said on the sync
server".

| | NotebookLM (Funktionsbild) | CORTEX |
|---|---|---|
| Input | Notebook of uploaded sources (PDF, pages, documents, videos) | Selection over the record: `Search "sync"` → 8 entries (`studio/tiles.png`) |
| Before it runs | – | the estimate line and a yes (`studio/confirm.png`) |
| Report / briefing | Briefing documents | Report in seven fixed sections, each line a quote with its source; the source list at the end (`studio/report.png`, `studio/report-sources.png`); Print / PDF, Attach proof |
| Outline | – (slides belong to newer versions; not in the Funktionsbild) | 5–25 slides, bullets ≤ 12 words, speaker notes with sources, Markdown with `---` (`studio/outline.png`) |
| Mind map, timeline | Mind maps, timelines | the same, every node and line with its sources (`studio/mindmap.png`, `studio/timeline.png`) |
| Quiz, cards | Flashcards and quiz | quiz with each answer's source; cards as proposals into Learn (`studio/quiz-graded.png`, `studio/cards-to-learn.png`) |
| Audio | Two-voice audio overviews | Studio's own briefing needs a model; without one the tile says "Needs an AI model · Notebooks reads it" and hands the selection to Notebooks, which reads a rules script aloud with the Mac's own voice (`studio/tiles.png`, `notebooks/audio-player.png`); with a model: script with sources, local voice, chapter marks |

**Where CORTEX is still worse**
- No language model is wired into the service yet: report and outline are **extracts** (the record's own
  sentences in order), not written prose; NotebookLM writes fluent briefings.
- Studio's own audio briefing needs a model; without one it hands over to Notebooks, whose overview is
  read by the macOS system voice — far from NotebookLM's natural two-host conversation.
- PDF goes through the system print dialog; there is no designed PDF with embedded fonts and a title page.
- Mind map and timeline are the notebook generators: topics come from word frequencies, so labels can be
  plain ("sync server", "device").
- The selection is search/space/period in the app; folders, projects, boards and collections exist in the
  API but have no picker on the page yet. No selection from the particle canvas (right-click "Studio ▸").
- Runs are immediate (No AI); a model run would need the job queue with progress and cancel (02 §2.2 step 3),
  which is not wired.

---

## Research (02 §7) — against Perplexity

**Why better.** The answer starts from what the person already knows and shows it apart from what only
the web says, so the reader sees at a glance what is new. Every sentence is checked against the person's
decisions and dead ends — a web page that recommends Electron is marked `CONTRADICTS A DEAD END` with the
reason it was dropped. Nothing leaves before the person sees exactly which words would go where, and the
words come only from the question, never from the record.

**The same task:** "Which desktop framework should Fieldbook use?"

| | Perplexity (Funktionsbild) | CORTEX |
|---|---|---|
| Before | Web search with an AI answer | the line "Would send “desktop framework fieldbook” to … · synthesis: No AI" (`research/preview.png`) |
| Sources | numbered sources | `FROM YOUR RECORD` (white chips) and `FROM THE WEB` (dashed `↗W` chips, domain, fetch date) kept apart (`research/answer-dead-end.png`, `research/web-source-focus.png`) |
| Your history | – | `KNOWN` / `NEW` per sentence; `CONTRADICTS A DEAD END` / `A DECISION` with the reason (`research/answer-dead-end.png`, `research/answer-decision.png`) |
| Offline / private | – | `Only my record`: nothing leaves (`research/only-my-record.png`) |
| Keep | Collections | Save as note (sources and fetch dates), Keep in Reader (`research/saved-as-note.png`) |
| Depth | research mode with many search steps | Quick (1 round, ≤ 8 pages) or Deep (≤ 4 rounds, ≤ 30 pages) |

**Where CORTEX is still worse**
- Without a model the answer is a list of the best sentences, not a written answer; follow-up questions
  are not a conversation.
- The only real search provider is a SearXNG the person runs or trusts; there is no built-in commercial
  search API, and no run against the real web was made while building.
- The contradiction check is by word overlap (no model check "contradicts / supports / unrelated", no
  check against active facts); it can miss a paraphrase and can flag a sentence that only mentions the option.
- Pages that need JavaScript to show their text come back empty (no script runs while loading).

---

## Reader and Daily Review (02 §8) — against Readwise Reader / Pocket

**Why better.** A highlight lands in the same record as the person's own thinking: CONNECTED shows what
they wrote about the paragraph, and the Daily Review shows what they thought **since** the highlight. A
highlight is a dated, sealed act of the person while the article stays the author's words, and any
highlight becomes a scheduled cloze card in Learn with its source attached. Pages are loaded only on the
person's Save and kept encrypted on the Mac.

**The same task:** "save an article on local-first software, mark two passages, note why one matters,
and review highlights tomorrow".

| | Readwise Reader / Pocket (Funktionsbild) | CORTEX |
|---|---|---|
| Save | articles, PDFs, newsletters, feeds | address (loaded once on Save), pasted text, HTML/Markdown/PDF file (`reader/saved-page.png`) |
| Read | distraction-free reading | 640-wide column, body type, hyphenation; library with progress (`reader/article.png`) |
| Highlight, note | highlights and notes, tags | select + H, N for a margin note; CONNECTED beside the text (`reader/selection.png`, `reader/highlighted.png`, `reader/margin-note.png`) |
| Daily review | daily review of old highlights | weighted, seeded draw from 04:00; "Since then you thought"; Keep / Less often / Turn into card / Done (`reader/daily-review.png`, `reader/daily-turned-into-card.png`, `reader/daily-empty.png`) |
| Export | to note apps | the record's own exports; cards as `.apkg` through Learn |

**Where CORTEX is still worse**
- No feeds, no newsletter folder, no browser extension "Save to CORTEX", no Readwise/Pocket/Kindle import yet.
- No tags on articles, no search inside the library, no reading of EPUB.
- CONNECTED and "since then" use word overlap (no embeddings wired), so they find fewer and plainer links.
- Highlights cannot yet be removed or edited from the page (Forget of the highlight entry works).
- PDFs show as text paragraphs with page numbers kept in the entry, not as the PDF page.
- On the phone there is nothing (the iPhone companion is phase 9).

---

## Global launcher ⌥Space (02 §9) — against Raycast / Spotlight

**Why better.** It answers from the person's own record with sources instead of a web search, and every
capture is sealed the moment Enter is pressed. Commands of CORTEX and of plugins run without opening the
main window. Before the sign-in it shows nothing of the record.

| | Raycast / Spotlight (Funktionsbild) | CORTEX |
|---|---|---|
| Search | apps, files, extensions | notes, entries, people and things, folders, commands by score (`launcher/search-atlas.png`) |
| Ask | AI chat (Raycast Pro), web answers | `?` three sentences from the record with dated sources (`launcher/ask-answer-with-sources.png`) |
| Capture | notes extension | `+` saved and sealed: `Sealed 21:14 · verified` (`launcher/capture-sealed.png`) |
| Commands | thousands of extensions | CORTEX and plugin commands (`launcher/commands-with-plugins.png`) |
| Locked | – | the lock line alone (`launcher/locked-nothing-shown.png`) |

**Where CORTEX is still worse**
- No apps, files, calculator, clipboard history or window management — only the record.
- No fuzzy matching or learned ranking; words must match.
- The shortcut is fixed to ⌥Space for now; a taken shortcut is only noted, not yet offered to change in Set-Up.
- The first press after the main window was closed builds the window (slower than 100 ms once).
- No Undo banner in the main window for a capture yet; the extractive (No-AI) answer is a list of passages.

## Plugin API (02 §10) — against Obsidian community plugins / Raycast extensions

**Why better.** Every plugin runs in its own process locked into the macOS sandbox, with declared rights
the person reads in plain words and confirms with Touch ID. Everything it writes is a dated ledger entry
with its name and version. It cannot send anything anywhere except the domains the person allowed.

| | Obsidian plugins (Funktionsbild) | CORTEX |
|---|---|---|
| Install | community marketplace, one click | a folder, rights in plain words, the yes with Touch ID (`plugins/waiting-for-yes-rights.png`) |
| Rights | none: a plugin can do what the app can | 14 rights, spaces, domains; refused calls `CX-PLUGIN-003` |
| Runaway plugin | slows or crashes the app | stopped at 64 MB / 2 s CPU, switched off with the reason (`plugins/stopped-over-memory.png`) |
| Network | anything | declared domains only, listed in What can leave this Mac (`plugins/what-can-leave-plugin-domains.png`) |
| Views | full DOM access | sandboxed frame without network (`plugins/settings-plugins.png`) |

**What ships.** One plugin: the example Weekly Digest (`crates/cortex-core/plugins/weekly-digest`), installed
from its folder like any other. The plugin pictures show four more: Calendar peek, Link check and Reading
stats (`scripts/fixtures/p8plugins`) and a "Memory hog" the demo script writes to show the memory stop. All
four are invented examples by "Invented Example" and do not ship.

**Where CORTEX is still worse**
- No marketplace, no ecosystem — one shipped example.
- The API is smaller in practice: no AI calls, no recall, no events delivered, views are static HTML.
- Plugin MCP tools and importers are registered but not yet offered to agents or the Bring-in hub.
- macOS only; the sandbox profile is Apple's deprecated (still working) `sandbox_init`.

## Importers for the comparison tools (02 §1, 04 §15)

**Why better.** One record takes the notes of every tool, each entry with its real date or an honest
"date unknown", sealed and searchable together. The same highlight from Kindle and Readwise is kept once.
Imports go through the same rules as everything else: exclusions, redaction, the echo rule.

| Tool | What comes in | What does not (yet) |
|---|---|---|
| Notion | pages, database rows, page links, properties | API import; databases as Collection types |
| Tana | nodes as outlines, supertag → type | fields of supertags, live searches |
| Capacities | objects with type and properties | media objects' files |
| Logseq / Roam | pages, journals with dates, block ids and refs | block refs resolved into text |
| Heptabase | cards with dates, whiteboard places, connections | whiteboards as `.canvas` boards |
| Mem / Reflect | notes with dates, collections/tags | checked only against invented exports |
| mymind | cards: content quoted, own notes human | images read by OCR |
| Kindle / Readwise / Pocket | highlights quoted, notes human and linked, saved links | Readwise API, Pocket article text |
| Todoist / Things | tasks as plans, comments linked | dates for Todoist (its CSV has none), tasks as phase-9 Tasks |
| Day One | entries by local day, photos, place kept out of AI | audio and video attachments |

Screenshots: `import/sources-from-comparison-tools.png`, `import/search-across-tools.png`,
`import/launcher-kindle-and-readwise-once.png`.

## Films

`docs/videos/phase8/canvas.mp4`, `collections.mp4`, `outline.mp4` (60 fps, film mode).
`docs/videos/phase8/studio.mp4`, `research.mp4`, `reader.mp4` — 60 fps, film mode.
`docs/videos/phase8/launcher.mp4`, `launcher-over.mp4` (staged, labelled), `plugins.mp4` (the Touch-ID sheet staged, labelled), `import.mp4` — 60 fps.
All phase-8 pictures and films since round 3 (2026-12-12) come from one build and one invented record
(`scripts/p8_one_record.sh`; `docs/reviews/phase8_round3_s.md`).
