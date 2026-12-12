# Phase 8 round 3, agent G — what the record makes (cards, quiz, mind map, slides, Research, Learn)

Branch `p8/r3-gen`. Decisions D-090 and D-091 (`docs/DECISIONS.md`). Critic: `docs/reviews/phase8_round2_criticA.md`
(item numbers from `docs/reviews/phase8_criticA.md`).

This round fixes code only. **No final shots or films were taken here**: agent S retakes every phase-8
picture from merged main. My own checks used throwaway shots of one debug build in `target/` (not
committed, deleted afterwards); what I saw in them is written below as "checked in a throwaway shot".

| Critic item | What changed | Proof |
|---|---|---|
| G2, L6, S1 rules cards and quiz junk | New `cortex_core::learn::phrase`: a rules-made card or quiz question asks only about a content phrase (number with unit, named thing, noun phrase after a determiner). Definitions only from "X is a/an/the Y" with a content-phrase subject. Gap questions are the full source sentence with a blank, never at the start. Distractors of the same kind (same unit, same name class, similar noun phrases). No good phrase → no card. One rule set for Learn proposals, the Notebooks Cards tile, both quizzes, Studio's option replacement | `crates/cortex-core/src/learn/phrase.rs` tests `the_critics_bad_cards_are_not_made`, `distractors_are_of_the_same_kind`; `crates/cortex-core/tests/learn.rs` `rules_cards_from_talk_are_full_sentences_or_nothing`; `tests/notebooks.rs` `card_suggestions_follow_the_quality_rules` |
| G2 raw `{{c1::…}}` in the Cards tile | The tile shows "[…]" (`clozeFront`) | `app/src/notebooks/model.test.ts` "show no raw cloze marks" |
| G5 "duplicate · 100 %" offered | Similarity ≥ 0.995 = the same card: not offered (`Made.already_cards`), and never listed; 0.92–0.995 stays a merge (15 test 12). The badge rounds down, so it never says 100 % | `tests/learn.rs` `the_very_same_card_is_not_offered_again`, `a_near_duplicate_becomes_a_merge_proposal` |
| N5, G6 Studio mind map words, overlaps | Topics are content phrases or words the sources use as nouns twice (`phrase::topic_ok` in `text::terms`): no "between", "read", "run", "add", "built". Labels are placed so none covers another and all stay inside the drawing (`placeLabels`) | `app/src/notebooks/model.test.ts` "never lie on top of each other"; `phrase.rs` `content_phrases_are_numbers_names_and_noun_phrases` |
| N11 raw id in Studio's source panel | The `rec_…` line is gone | `app/src/studio/StudioPage.tsx` (Evidence) |
| G12 Studio audio tile | Spec 02 test 27 stays ("Needs an AI model"). The tile adds "read aloud by this Mac in Notebooks" and hands the selection over to Notebooks, which reads a rules script with the Mac's own voice | `app/src/studio/studio.test.ts`; `tests/studio.rs` `t27_…` still green |
| G3, N10 slides spill over | At most two bullets / 32 words per slide, "(continued)" slide for the rest; the page shrinks the whole deck's text (one size) until every slide fits its 16:9 box | `notebooks::studio::split_bullets`; `app/src/notebooks/OutputView.tsx` `useDeckFit` |
| R1 Research skips the record's decision | The evidence entry of an active decision weighs ×3, a sentence that states a decision ×2, so it leads the No-AI answer | `tests/research.rs` `the_answer_leads_with_the_records_own_decision` (fails without the change) |
| L2 forgetting map | Learn demo seed: 160 accepted cards from the record (was 8); the project with the most cards was last studied 95 days ago, so its region fades and the existing weak-region label "· fading · N % recall" has a group to name. Lens: the colour box's label column takes only what it needs; "Words" stands above its three choices on the full width | `crates/cortex-core/tests/learn_seed.rs`; `app/src/shell/Lens.tsx`, `shell.module.css` |
| G7 system-blue radios | Radios drawn with the page's tokens (line, text colour) in Notebooks and Studio | `notebooks.module.css`, `studio.module.css` |
| G8 Compare header clipped | The title wraps; the button keeps its width | `notebooks.module.css` `.outHead` |
| G9 three sources share one title | A demo dialogue that comes back is titled "… (again, 14 March)" | `demo/src/lib.rs` |
| G10 Browse 8 vs chart 59 | Browse says "8 of 74 cards match this search"; the chart says "59 cards in review · 15 new or learning · 74 in all decks" | `app/src/learn/cards.test.ts` |
| P3 graded quiz without the chosen answers | After grading, the radios and fields show the answers that were graded; a wrong one says "You chose: …"; an empty one "Not answered" | `app/src/studio/StudioPage.tsx`, `app/src/notebooks/OutputView.tsx` |

## Not done, staged or open

- No final pictures or films (agent S, after the merge).
- **What I saw in throwaway shots** (one debug build of this branch, invented records under `target/`,
  1440×900, deleted afterwards): Studio mind map labels "sync server, device, relays, devices, SQLite,
  Postgres, database, notes, trip, server", none on another; the graded Studio quiz shows the chosen
  radio and "You chose: … The record says: …"; quiz radios drawn in the page's colours; the Studio audio
  tile reads "Needs an AI model · Notebooks reads it" inside its tile; Research's first answer line is
  "We decided on Tauri 2 for the desktop app because the bundle stays under 10 MB."; the Notebooks
  Cards tile shows "We decided to use […] on each device…" with no cloze marks; the Compare title
  wraps and "Back to the chat" is whole; no slide spills over its box; Learn's brain in Knowledge colour
  labels "CLAUDE CODE · FADING · 80 % RECALL", "Knowledge" and "Machine" are not cut; Browse says
  "160 of 211 cards match this search" and the interval chart "211 cards in review · 211 in all decks";
  the six open proposals show no "100 %".
- **Still weak (honest):**
  - The rules make few cards from talk. The Studio quiz over the "sync" selection had 3 questions, one
    multiple choice; the Notebooks Cards tile 3 suggestions. That is the price of "an empty result beats
    junk". Some made questions are plain ("The […] relays encrypted changes, …" → "sync server").
  - To fit, the deck's text shrinks to about 70 % on a narrow output column; it stays readable but small.
  - The forgetting map: 160 of the record's 6,000 shown entries carry cards, so most of the brain stays
    "no cards" grey and the faded points are few (9 below 70 %). The weak region the label names is the
    Claude Code source at 80 % recall, not one project. More carded entries would need more distinct
    sentences in the demo corpus (its dialogues repeat).
  - Studio's own audio briefing still needs a model (spec 02 test 27); without one the tile hands over to
    Notebooks. The hand-over starts a timeline first when nothing is open, to have something to hand over.
  - The Learn seed now learns a repeated sentence once per entry it stands in (made by the same rules and
    checks, accepted directly), so the map has enough points; Learn's own duplicate rule (G5) would not
    offer these as proposals.
- **Not my items:** X1–X11, C3–C15, D1/D2, G1, G4, G11, G13, G15, G16 (agent U); owner items (b).

## Checks (this branch)

- `cargo fmt --all -- --check`: clean. Clippy `-D warnings --all-features --tests` on cortex-core,
  cortex-demo, cortex: clean.
- `cargo test -p cortex-core -p cortex-demo --no-fail-fast`: 1,072 passed, 3 failed. The three are
  `tests/builtin.rs` (`t22_04`, `t22_12` ×2): they need the debug `cortex-llm` helper binary, which only a
  workspace build makes (it compiles llama.cpp); not built here to keep load and disk low. Not touched by
  this branch.
- `cargo test -p cortex --no-fail-fast -- --skip sec23` (the sec23 tests build release apps; skipped by
  the disk rule): 145 passed, 9 failed, all nine `builtin_tests::*` for the same missing `cortex-llm`
  helper. This branch changes only the Learn search route in this crate (`learn_api.rs`, the `all` count).
- app: `tsc --noEmit` clean, `eslint --max-warnings 0` clean, `prettier --check` clean, `vitest run`
  84 files / 725 tests passed; `gen_css_types.py --check` clean.
- `scripts/forbidden.sh`: clean. `scripts/check_no_test_unlock.sh`: no release binary was built (disk
  rule); `--expect-present` on this branch's debug binary finds the unlock, so the check itself works.
- Spec test logs: `docs/logs/phase8/spec15_t10-13_cards_g.log`, `spec15_t18-23_notebooks_g.log`,
  `spec02_t23-27_studio_g.log`, `spec02_t28-30_research_g.log`, `phase8_r3_rules_phrase_unit_g.log`.
