# Phase 8 "Superset I – thinking and learning" — critic A, round 3

Date: 2026-12-12. Read-only review of main at c385cbf. I built nothing, started no service and called no model.
I opened all 111 stills under `docs/screenshots/phase8/` (the 2880-px ones one by one, the 1440-px Lab views in
pairs at full width). I made a 12-frame sheet of each of the 18 films and pulled single frames where a sheet
was too small to read. I read the three round-3 reports, D-090 to D-093, the round-3 parts of PROGRESS,
CHECKLIST and SUPERSET, and the eight logs under `docs/logs/phase8/`. I checked by search in the code:
the content-phrase rules (`crates/cortex-core/src/learn/phrase.rs`), the duplicate cut (`learn/suggest.rs`,
`SAME_AT = 0.995`), the model call on a reader (`crates/cortex/src/builtin_api.rs` `with_ask_model`,
`builtin_tests.rs` `a_slow_model_call_leaves_the_writer_free_and_can_be_cancelled`) and the two doc scripts.
`scripts/check_docs_private.sh` and `scripts/check_doc_links.py` both say ok.

## Verdict

| | Round 1 | Round 2 | Round 3 |
|---|---|---|---|
| **Overall, as the material stands** | 5.5 | 5.8 | **6.2** |
| **Overall, owner-only items waived** | — | 6.3 | **6.8** |

**Not a pass. The owner's bar is 7.0.** It is close.

What moved: every still and film is new and from one record. The rules no longer make "What is Nothing?"
cards; Learn proposals and the Cards tile are full sentences with a real blank. Slides fit their boxes. The
evidence panel is a real picture. The garbled sidebar and "VOICE & FILES" are gone. The Canvas fill preview,
the outline seal, the CRT letter and the Scoreboard layout are fixed on screen. Both frame-time tests were
measured. Staged parts are labelled STAGED in every frame.

What holds it under 7:

1. **Research got worse.** Saved Research notes come back as "your record", with raw `rec_…` ids in
   backticks. The record's own decision is marked "CONTRADICTS A DECISION" against itself. Two sentences that
   agree with a decision are marked as contradicting it. One line reads "is a — for us".
2. **Some proof pictures still do not prove.** Three sets of stills are byte-identical copies (Daily Review
   ×3, highlight/margin note, plugins). The cross-tool search still shows "Loading…". The launcher still that
   should show a model answer shows the No-AI fallback with raw byte counts.
3. **Model text is not faithful.** The Notebooks audio script invents claims ("ensure all devices have
   synchronized clocks") and puts a source box behind them. The interrupt answer quotes the question back.
4. **Films and stills drift apart.** Counters move from 64 to 390. The Collections film says "not named in
   the record yet" where the still says "named 3×". Some faults are only in the films (cut card bodies and
   `relates_to` in Canvas, grey discs in the import film, a request listed as a decision in Studio).

## Scores per area

| Area | R1 | R2 | R3 | Why |
|---|---|---|---|---|
| Learn | 6.5 | 7.0 | 7.5 | Proposals are full sentences with a blank and their quote; no 100 % duplicate. Counts agree. The forgetting map is still mostly grey and its weak region is a source. The "From my record" deck holds one sentence on up to six cards. |
| Notebooks | 4.5 | 6.5 | 7.0 | Cards tile, slides, evidence, quiz radios, Compare header fixed. Audio script invents claims with sources; interrupt answer echoes the question; header says "Built-in model" over No-AI answers. |
| Canvas | 6.5 | 6.5 | 7.0 | Fill preview fixed (one heading per phase, readable, rules line). Film's kept layout shows cut card bodies ("o slow above 20,000 changes.") and a raw `relates_to`. |
| Collections & types | 6.5 | 6.5 | 7.0 | Calendar, suggestion with evidence, board, history fixed. ISBN still cut. Film and still disagree on mentions. |
| Outliner | 6.5 | 6.5 | 7.5 | Seal and version shown in still and film. History panel still says v1. |
| Studio | 5.5 | 6.0 | 6.5 | Quiz shows chosen answers; no raw id; still mind map clean. Film report lists "Summarise what we decided today in three lines." under Decisions; film map has "mode", "phase", "different problem"; Cards "0 sources"; timeline text runs under the date. |
| Research | 6.5 | 6.5 | 5.5 | Regression: raw ids, self-citation of saved notes, wrong contradiction marks, junk dead-end line. |
| Reader + Daily Review | 7.0 | 7.0 | 6.0 | Reader is fine. Daily Review is the empty state in all three "proofs" and in the film; the turn-into-card step and the note field are not shown. |
| Launcher | 6.0 | 6.5 | 7.0 | Staged over-window film is honest and labelled. "Open Plugins" fixed. The `?` still shows the fallback with raw byte counts; search lists "Atlas sync engine" twice. |
| Plugin API | 6.5 | 6.5 | 7.0 | Touch-ID press staged and labelled; doc says one plugin ships. One proof still is a copy of another. |
| Importers | 6.0 | 6.0 | 6.5 | X1 and X2 fixed. The cross-tool proof shows "Loading…" and names no tool. Import film has grey disc artifacts and "Things chats", "Tana chats". |
| Candidates + Hypothesis tree | 6.0 | 6.0 | 6.5 | Sentence readable now ("Both talk about replication and test."). Tree crown is still one green mass (V5); a label joins title and question. |
| Scoreboard | 5.5 | 5.5 | 7.0 | V2 and V3 fixed. |
| Session Spectrum | 6.5 | 6.5 | 7.0 | V4 fixed. Event log shows raw `((blk_…))`. |
| CRT start | 5.5 | 5.5 | 7.5 | Large letter, numbers agree with the record. |
| Acceptance line, as it stands | 3.0 | 3.0 | 3.5 | No side-by-sides, no LongMemEval. 15/25 measured and met on a quiet Mac. 13/18 measured, not met, 200,000 threads not reached. |
| Acceptance line, owner items waived | — | 5.5 | 6.5 | Measurements and a merged-main test run are recorded. Left for builders: 200,000 threads in 13/18. |
| Honesty of the docs | 8.0 | 7.5 | 7.0 | Frank about the memory gate, counters and staging. Wrong about G4, G16, D2, the evidence source number and "square" radios. |

The waived overall (6.8) is the mean of the fifteen feature areas. The as-it-stands score also weighs the
acceptance line.

## Checklist of round-2 items

fixed = seen in a picture or film frame. partly = seen, with a fault left. not = still wrong or not shown.
code = test or source only. Paths are under `docs/screenshots/phase8/` unless stated.

### Round-2 new defects (G1–G16)

| # | State | Proof |
|---|---|---|
| G1 privacy in docs | fixed | search of `docs/` for the real name and folder finds nothing; `check_docs_private.sh` ok |
| G2 Cards tile junk | fixed | `notebooks/card-suggestions.png` ("conflict resolver", "40,000 changes", "four minutes"), no `{{c1::` |
| G3 slides spill | fixed | `notebooks/slides.png` |
| G4 cross-tool search proof | **not** | `import/search-across-tools.png`: right panel "Loading…", six own entries, no tool named |
| G5 100 % duplicates offered | fixed | `learn/review-proposals.png`; `SAME_AT = 0.995` in `learn/suggest.rs` |
| G6 Studio map overlaps | fixed in still, partly in film | `studio/mindmap.png` clean; `studio.mp4` 11.5 s has "mode", "phase", "file", "different problem" |
| G7 system-blue radios | fixed | `notebooks/quiz.png`, `studio/quiz-graded.png` (round, page colours; the report calls them square) |
| G8 Compare header | fixed | `notebooks/compare.png` |
| G9 same source titles | partly | every source now ends "(again, date)"; none reads as the first |
| G10 card counts | fixed | `learn/browse.png` "160 of 211", `learn/stats-calm.png` "211 in all decks" |
| G11 "not built" vs web | partly | `plugins/what-can-leave-plugin-domains.png` "on · no search service chosen yet", while Research shows fetched pages |
| G12 Studio audio tile | fixed | `studio/tiles.png` |
| G13 dead doc links | fixed | `check_doc_links.py` ok |
| G14 films vs stills | partly | all 18 films new; drift listed in H11 and H20 |
| G15 model call holds the writer | code | `with_ask_model` runs on a reader, test exists; Studio report and Canvas fill still hold it (D-092); no stage line on screen |
| G16 launcher `?` answers | partly | only in the staged `launcher/over-another-window.png`; `launcher/ask-answer-with-sources.png` is the fallback |

### Round-1 items still open in round 2

| # | State | Proof |
|---|---|---|
| P3 graded quiz without choices | fixed | `studio/quiz-graded.png` ("You chose: Friday. The record says: Atlas.", "Not answered") |
| P4 "Your AI laid out" | fixed | `canvas/fill-preview.png` "Laid out by rules — no model ran" |
| P5 plugin count in doc | fixed | `docs/SUPERSET.md` Plugin API |
| P7 one build | partly | one build and record; counters drift (H11) |
| L2 forgetting map | partly | `learn/brain-knowledge.png`: label "CLAUDE CODE · FADING · 80 % RECALL", "Knowledge" and "Machine" whole; brain mostly grey/white |
| L3 anki21b | code/owner | test-built package only |
| L6, L8 proposals | fixed | `learn/review-proposals.png`; some lack context ("Four of the five read well at […].") |
| L14 empty turn frame | fixed | `learn.mp4` turns show text |
| N5 Studio map words | partly | see G6 |
| N8 evidence panel | fixed | `notebooks/evidence.png` (it shows Source 4, the report says Source 1) |
| N10 slides | fixed | `notebooks/slides.png` |
| N11 raw id in Studio | fixed | `studio/report.png`; but raw ids now in Research (H2) |
| S1 quiz options | partly | `studio/quiz-graded.png`: same-kind options, but "Friday" beside names, "launch discount" |
| S4 torn opening | partly | `studio/report.png` Summary says one thing three times |
| R1 decision in answer | partly | `research/answer-dead-end.png` leads with "We decided on Tauri 2…", but from a saved Research note, with a raw id, marked as contradicting itself |
| D1 hint on Daily Review | fixed | `reader/daily-review.png` has no Reader hint |
| D2 note field size | **not shown** | `reader/margin-note.png` is byte-identical to `reader/highlighted.png`; no open field |
| X1 garbled sidebar | fixed in stills | `import/sources-from-comparison-tools.png`, `plugins/what-can-leave-plugin-domains.png`; `studio.mp4` 0.3 s still shows the start scramble |
| X2 "VOICE & FILES" | fixed | `import/sources-from-comparison-tools.png` (Notes & vaults, Exports) |
| X3 raw Markdown | fixed in launcher | `launcher/search-atlas.png`; Spectrum log shows `((blk_…))` |
| X7 over another window | staged, labelled | `launcher/over-another-window.png`, `launcher-over.mp4` |
| X8 plugin colours | owner | — |
| X9 Touch-ID press | staged, labelled | `plugins.mp4` ("STAGED · DEBUG DEMO") |
| X10 import film cut | fixed | `import.mp4` |
| X11 "Open Plugins" | fixed | `launcher/commands-with-plugins.png` |
| C1, C2 link labels | partly | `canvas/board.png`, `canvas/arrow-types.png` say "relates to"; `canvas.mp4` 10.4 s shows `relates_to` |
| C3–C5 fill preview | fixed | `canvas/fill-preview.png` |
| C6 excerpt repeats title | fixed | `canvas/board.png` |
| C7 ISBN cut | **not** | `collections/table.png` "978-04410135…" cut at the edge |
| C8 gallery | partly | `collections/gallery.png` "named 3×"; `collections.mp4` 8.5 s "not named in the record yet" |
| C9–C13 | fixed | `collections/calendar.png`, `suggestions.png`, `history.png`, `board.png` |
| C14 raw embed | fixed | `outline/embed-and-reference.png` |
| C15 seal in film | fixed | `outline/seal-not-yet.png`, `outline/seal-version-change.png`, `outline.mp4` |
| V1 junk sentence | fixed | `candidates/candidates-full-4.0s.png` |
| V2, V3 Scoreboard | fixed | `scoreboard/scoreboard-full-4.5s.png` |
| V4 Spectrum overlap | fixed | `spectrum/spectrum-full-7.0s.png`, `multiples.mp4` |
| V5 tree crown | not | `tree/*.png`, `tree.mp4` |
| V6 window title | fixed | "cortex — Candidates"; the sidebar still marks Brain |
| V7, V8 CRT | fixed | `crt-boot/crt-boot-full-9.0s.png` |
| K3 merged-main run | fixed | `docs/PROGRESS.md` round-3 section |
| K4 anki21b wording | fixed | `docs/SUPERSET.md` l. 146 |

### The (a) list of round 2

| (a) | State |
|---|---|
| 1 re-shoot and re-film from one build | fixed, with drift (H11, H20) |
| 2 rules card and quiz maker | fixed |
| 3 garbled sidebar, "VOICE & FILES" | fixed |
| 4 forgetting map | partly |
| 5 replace wrong proof shots | partly: evidence and quiz fixed; cross-tool still wrong; three new copy sets (H1) |
| 6 slides, Studio map, raw id | fixed in stills |
| 7 privacy in reviews | fixed |
| 8 measure 13/18 and 15/25, merged run | done; 13/18 not met, 200,000 threads not reached |
| 9 no 100 % duplicates | fixed |
| 10 Research decision, one model answer | partly; no model answer in Research (memory gate, honest) |
| 11 fill preview, seal, plugin doc, Reader notes | fixed except D2 not shown; X8 owner |
| 12 small items | mostly fixed (G9, G11 partly) |
| 13 free the writer | code; Studio and Canvas fill excepted |

## New defects (round 3)

| # | Sev | Finding | Proof |
|---|---|---|---|
| H1 | B | Byte-identical "proof" stills, the same fault as N8 last round: `reader/daily-review.png` = `daily-turned-into-card.png` = `daily-empty.png` (all "Nothing to review today"); `reader/margin-note.png` = `highlighted.png`; `plugins/waiting-for-yes-rights.png` = `settings-plugins.png`. The Daily Review card and the turn-into-card step are not in any still or in `reader.mp4`. SUPERSET cites these as proof | md5 of the files; `docs/SUPERSET.md` l. 274–275, 317 |
| H2 | B | Research quotes saved Research notes as "your record": the source line reads "Research: Which desktop framework should Fieldbook use?", and the quote carries a raw id in backticks, `` (`rec_01M9KTYKN6KZ3DD3ZWJXY7ENKF`) ``, in the answer and in the source panel. Cause: the saved note writes `(`{id}`)` per own source (`research/mod.rs` l. 1320) and recall finds it again | `research/answer-dead-end.png`, `only-my-record.png`, `saved-as-note.png`, `web-source-focus.png` |
| H3 | B | Wrong contradiction marks: the decision "We decided on Tauri 2…" is marked "CONTRADICTS A DECISION" against "Use Tauri 2"; "With SQLite on the device, a sync server built on Postgres would only add a second database" and "a sync server only relays encrypted changes" are marked as contradicting the SQLite decision they support | `research/answer-dead-end.png`, `research/answer-decision.png` |
| H4 | B | Junk text: "Your dead end Electron for the desktop app is a — for us: the laptops in the field are old" (the words "dead end" cut out of the sentence) | `research/answer-dead-end.png` |
| H5 | B | Proof claims that the picture does not show: G4 (see above); G16 still "No written answer this time: Waiting for memory (3672129536 free, 4351550624 needed)", raw bytes; the report names Source 1 for the evidence panel, the picture shows Source 4 | `import/search-across-tools.png`, `launcher/ask-answer-with-sources.png`, `notebooks/evidence.png` |
| H6 | B | Canvas film after "Keep": card bodies start mid-word ("o slow above 20,000 changes.", "al failed on half of the test networks.", "t.", "hat.", "st core.") and one arrow label is raw `relates_to` | `docs/videos/phase8/canvas.mp4` 10.4 s |
| H7 | B | Import film: large grey discs and a light cone lie over the brain in every search frame; the "Atlas" search lists only Claude Code entries; tool regions are named "Things chats", "Tana chats", "Reader chats" | `docs/videos/phase8/import.mp4` 6–10 s |
| H8 | B | The model's audio script says things the record does not hold, each with a source box: "So we must ensure all devices have synchronized clocks…", "This highlights the importance of hardware synchronization…", "It is a perfect balance of speed and accuracy". "Every line has its source" is true in form only. The interrupt answer to "Why did the merge queue stop using wall time?" quotes the question itself | `notebooks/audio-player.png`, `notebooks/audio-script.png`, `notebooks.mp4` |
| H9 | B | Studio report in the film lists a request as a decision: "Summarise what we decided today in three lines." The round-3 fix covered the Notebooks briefing only | `docs/videos/phase8/studio.mp4` 5.5 s |
| H10 | C | Learn "From my record" deck: "Ben asked whether Atlas could sync attachments too, not just notes." on six cards, "The relay never sees…" on three (the seed bypasses the duplicate rule); one front is cut without an ellipsis ("as a c") | `learn/browse.png` |
| H11 | C | Counters drift across pictures of the one record: Review 64 / 170 / 390; Learn 76 / 77; entries 50,187 / 50,188 / 50,199 / 50,203; Concepts 190 / 208. Learn film stats (92 %, 4 answered, 74 due) differ from the still (94 %, 1, 77). The report admits the Review drift | many; `learn.mp4` vs `learn/stats-calm.png`; `collections.mp4` vs `collections/gallery.png` |
| H12 | C | Notebooks: header "Built-in model · test" over "No AI · quoted from your sources" and a sidebar "NO AI RUNNING NOW"; `mindmap-full-motion.png` is the same map with the header "No AI · rules" under "Written by qwen3.5-4b" | `notebooks/chat-footnotes.png`, `notebooks/mindmap-full-motion.png` |
| H13 | C | People table: "Last contact 2026-12-12" for every author, Frank Herbert included. Filter shot: the global search field also holds the filter text. Dune suggestion "Finished 2026-12-01" rests on "Bought a used copy of Dune… for the train" | `collections/people.png`, `collections/filter.png`, `collections/table.png` |
| H14 | C | Studio: "(date not proven)" glued to the text and long lines run under the date column; Cards result "0 sources" with one proposal; outline slides 3 and 4 hold the same four lines; the stills open the 11-Dec v1 outputs, the film makes v2 from 1,501 entries | `studio/timeline.png`, `studio/report-sources.png`, `studio/cards-to-learn.png`, `studio/outline.png` |
| H15 | C | Source guide repeats the same three sentences under every source; chips "core", "file". Briefing lists answered questions as open ("Why did we stop storing the change log as one JSON file?") | `notebooks/source-guide.png`, `notebooks/briefing.png` |
| H16 | C | Lab and board odds: Spectrum log shows `((blk_y4swzzfnwx))`; tree label "Atlas sync engine Why is the replication te…"; the Lab views mark Brain in the sidebar; the 5,000-card outline view at 5 % runs past both edges; outline history stays "v1" after "version 2 (was 1)" | `spectrum/spectrum-full-4.0s.png`, `tree/tree-full-3.0s.png`, `canvas/five-thousand-outline-view.png`, `outline/seal-version-change.png` |
| H17 | C | Occlusion answer does not name the hidden part; the picture still moves up about 64 px on the turn | `learn/occlusion-answer.png` |

Privacy sweep: no real name, home path or worktree name in any still, film frame or doc I opened. The record
lives under `/tmp/cortex-demo/…`; the names in it are invented or public authors. Staged parts carry their
label in every frame.

## (a) Builders can fix

1. Research: do not recall CORTEX-written Research notes as own sources (or drop their id lines); never show
   a raw id; a sentence that states or supports the decision is not "contradicts"; keep "dead end" in the
   quoted sentence (H2–H4).
2. Retake the copied stills as real states: a drawn Daily Review card and its turn into a card, the open
   margin-note field, the plugin waiting for the yes; a cross-tool search with the panel loaded and tool
   names; a launcher model answer or a correct claim (H1, H5).
3. Check model output against the record before it gets a source box; let the interrupt answer use the
   script line, not echo the question (H8).
4. Film fixes: Canvas kept bodies and `relates_to` (H6), import film discs and "chats" names (H7), Studio
   request-as-decision and map filler words (H9, G6).
5. Take stills and films in one pass so counters and outputs agree, or say per picture which state it shows
   (H11, H14).
6. Smaller: ISBN column (C7), timeline layout, source guide repeats, Learn seed duplicates, raw `((blk_…))`,
   outline history version, tree crown (V5), 200,000 threads for 13/18, Studio and Canvas fill off the writer.

## (b) Only the owner can supply or decide (waived in the 6.8)

Side-by-sides with the original tools. Anki export test 2 and a real `anki21b` file. A real web search
provider. Real exports of the fifteen tools. LongMemEval. A voice key. The colour choice (red in Research and
plugin status). The mind map look. Frame rates on an M1 or a quiet Mac.

## What cannot be judged

- Sound of the audio overview.
- Whether the whole suite passes on main today; I read the recorded counts and the logs, which are branch runs.
- The progress and Cancel line of a slow model call (test only, no picture).
- The real global launcher window and the real Touch-ID sheet (staged).
