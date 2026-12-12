# Phase 4 rework, round 1 — Your AI, Recall Log & Memory Inspector, Set-Up

Answer to `phase4_criticA.md` (6/10) for three of its areas. One line per defect: defect → what changed →
proof. Screenshots in `docs/screenshots/phase4/`, made by `scripts/p4_shots.mjs` (headless Chrome,
Vite on port 5241 with `app/vite.shots.config.ts`) against a development service on an **invented
record** (`target/p4home`: the demo corpus, 50,000 entries, plus the invented memory of
`p4ui_api::seed`; invented home for the agents). Every page is opened with `motion=full`, so no
screenshot saves view settings. States marked *(store)* were set in the page's store, because the
service cannot be brought into them without an AI call, a real model or a broken install; states
marked *(service refuses)* replace one service answer with the error it gives.

## Your AI column & talk-to-it

- Same question, two opposite answers → root cause: an Ask answered from the recall results cache has
  no ranking, so the abstention gate counted 0 strong units and said "I couldn't find this"; and with
  vectors present the gate wanted cosine ≥ 0.45 even for passages holding the words. The gate now counts
  the question's words in the packed unit itself (cached or not) and passes a unit with ≥ 50 % of them
  *or* cosine ≥ 0.45 (`recall/ask.rs` `strong`) → test `ask_first_mention_is_the_persons_own_in_date_order_and_one_answer_per_question`
  (same answer twice, through the cache, with and without a fake embedder); `ai-again.png` (the
  question twice in one chat, the script fails if the two answers differ), `ai-answer.png`, `ai-narrow.png`.
- Never "couldn't find" above matching entries → same gate; the abstention lists its closest entries as
  chips only (their words are in SOURCES) → same test (abstention's entries do not hold the words),
  `ai-show.png`.
- "First mention" from assistant lines / not in date order → new `channels::first_mentions`: the
  topic's mentions (question frame words such as *write, raise, talk* removed, `query::topic_tokens`) in
  `claimed_at ?? created_at` order, the person's own (`author = 'human'`) first; the answer says "First
  mention: 2 March 2026, in your own words [1]" (or that only the assistant raised it); sources numbered
  in that order → same test (an assistant line two days earlier does not win), `ai-answer.png`.
- Banner claims a topic that was not applied; canvas count disagrees → "show me …" lights only the
  topic's entries inside the period and counts them; the banner names only what was applied ("Your AI
  is showing last spring; nothing about render queue"), the canvas counter adds "· 1,477 lit", the action
  line repeats the same numbers ("Anatomy · 1 Mar – 31 May 2026 · 16,280 entries · 1,477 about “merge
  queue”"); the Ask behind it asks the topic and its time, not the command words; time words are no
  longer topic words in recall (`query.rs` `TIME_WORDS`); a form is not a topic ("show me the clusters")
  → vitest `names only what was applied`, `keeps the counts of the canvas in the action line`,
  `a form is not a topic`; `ai-show.png` (nothing about the topic), `ai-show-hits.png`.
- Answer is a raw dump → the No-AI answer is one or two sentences with chips ("First mention: …",
  "Closest passages in your record: [1] [2] …"); the passages travel as citations cut to an excerpt of
  ≤ 240 characters around the topic (`ask::excerpt`) and show in SOURCES (excerpt, then "You · 2 Mar 2026")
  → tests `excerpts_keep_the_topic_in_view` and the Ask test above (answer ≤ 2 lines, no passage words);
  `ai-answer.png`.
- Action line truncated → it wraps; the count is never cut → `ai-show.png`, `ai-actions.png`.
- Narrow window: column covers the brain, labels and SOURCES cut → at 960–1099 px the column still lies
  over zone C (08 §4.8) but the picture moves into the free part and fits it, also after a new form lands
  or the start view is called; closing gives the canvas back. The chat log stays at its end while an
  answer and its SOURCES grow → `ai-narrow.png` (1024 × 768).
- Missing states → `ai-banner-stack.png` (`+2` opened), `ai-undoing.png` *(store: the undo of a window
  action ends within a frame)*, `ai-undone.png`, `ai-undo-failed.png` *(store)*, `ai-error.png`
  *(service refuses: CORTEX_UNAVAILABLE)*, `ai-not-set-up.png` *(service refuses: NO_PROVIDER; new line
  "No AI is set up. You can still search with ⌘K." + "Set up an AI")*, `ai-budget.png` *(service
  refuses: BUDGET_EXCEEDED; field disabled, "This month's budget is used up. It resets on 1 Jan 2027." +
  "Change budget")*, `ai-local-only.png` *(store: `left_out`; "Medical was left out: it is local only.")*,
  `ai-hover.png` (Copy · Helpful · Not helpful as 20 × 20 icon buttons over the head's right end), `ai-model.png` *(store: this build's Ask runs
  No AI and no model may be called; the head shows the model's name, the dropdown its chevron)*. A No-AI
  answer now says "No AI" in its head instead of nothing. New notice logic: vitest `says what keeps the
  AI from answering`.

## Recall Log & Memory Inspector

- GAVE "0 L · 0 N" above a full block → the service counts the context passages too (`passages`); GAVE
  shows only the kinds a read holds ("30 C", "1 L · 2 C", "2 L · 1 D · 2 Dc · 1 P"), "nothing" for an
  empty read; the key is the column head's tooltip → tests `gave_counts_the_passages_of_a_full_block`,
  `recall_log_pages_filters_and_details` (for every read the counts add up to the block's lines), vitest
  `counts the context passages`; `recall-log.png`, `recall-log-open.png`.
- 30-day list shows only HH:mm → day dividers ("Thu 3 Dec 2026") wherever a new day starts in a range
  longer than Today; the GAVE column is wide enough for its longest form → vitest `marks where a new day
  starts`; `recall-log-30d.png` (30 days, client Claude Code).
- Fixture data unmarked; lesson counters disagree → the status shows the boxed **DEMO CORPUS** label
  whenever the record holds the demo corpus or invented fixtures (`live::is_demo`, `status.demo`); the
  invented reads now differ (eight reads with their own items, times vary), each block is written from
  the items its row lists, and the lessons' "used N×" counts the reads that gave them (corrected 3× / 2×
  as the blocks say; evidence linked to the person's own words when the record has some) → tests
  `recall_log_pages_filters_and_details` (used = given; DEMO flag), `record_numbers_of_ids` (fresh record:
  no flag); DEMO CORPUS bottom left in every screenshot, `you-lessons.png`.
- Opened block cut mid-sentence → no fixed height: the whole block down to `</cortex_memory>`, brought
  into view → `recall-log-open.png`.
- Missing states → `recall-log-empty.png` *(store: this record has reads)*, `recall-log-gave.png` and
  `recall-log-over.png` (tooltips drawn by the page, so a screenshot shows them), `recall-log-client.png`
  (client filter open), `recall-log-search.png` (search in use), `recall-log-narrow.png`.
- Memory Inspector: "FACTS · 5" while 2 are listed → the head counts the list ("Facts · 2 of 5" on
  Active, "Facts · 5" on All); the entity field has its chevron; a retracted fact offers no Edit → vitest
  `counts the facts it lists, and no Edit on a retracted fact`; `memory.png`, `memory-all.png`,
  `memory-empty.png`, `memory-narrow.png`.

## Set-Up screen

- Connected shown with the toggle off; no way to disconnect → one switch per agent, on = connected (every
  found agent starts on); switching a connected agent off plans "Disconnect {agent}" (`/config/remove`,
  with backup); after the run the rows are read again, so the switch shows what is now true; the word
  beside it says CONNECTED / WILL CONNECT / WILL DISCONNECT → vitest `switch on = connected …`,
  `one switch per agent, on = connected; switching a connected agent off disconnects it`; `setup.png`,
  `setup-run.png`, `setup-narrow.png`.
- Duplicate "Connect" control → the switch has no visible label (its name is "{agent} connected" for
  VoiceOver); nothing else in the row connects → same test (no "Connect" text); `setup.png`.
- Scrolled content under the title bar, wordmark half cut → wordmark and title are a sticky head with
  the page's background; the list scrolls under it → `setup-run.png`, `setup-running.png`.
- Diff lines and path header cut → diff and snippet wrap (`pre-wrap`, break anywhere) → `setup-diff.png`.
- Green status colour → CONNECTED, ✓ and the failed mark are in the neutral greys (08 §1: green only for
  "verified") → `setup-run.png`, `setup-error.png`.
- Missing states → `setup-running.png` *(store: the steps take milliseconds here; loading line and
  RUNNING on the step that runs)*, `setup-error.png` *(service refuses: one agent's config write;
  SKIPPED row with the reason, the run goes on)*, `setup-none.png` *(store: the invented home has agents;
  "No AI agents found on this Mac. …")*.

## Gate

`cargo fmt --all --check`; `cargo clippy --workspace --all-targets -D warnings`, also with
`cortex/dev-identity,cortex-app/dev-identity`: clean. `cargo test --workspace --features
cortex/dev-identity,cortex-app/dev-identity --no-fail-fast`: 1,233 passed, 4 failed under load — the three
wall-clock `hooks_api` tests (D-056, 204 ms against a 200 ms cut) pass alone (13/13), and `audit_script`
needs `node` on the PATH and passes with it. `cargo test -p cortex --bin cortex -- setup_api mcp_host`:
8/8. App: `tsc --noEmit`, `eslint .` clean, `vitest run` 598/598.

## Not in this round

The tutorial, the four animations, Carry over and the built-in AI are other packages. Touch ID approval
per agent is a native panel of the shell and cannot be shot from the browser.
