# Phase 3 – The brain · working plan

Source of truth: `spec/10_phasen.md` (Phase 3), `spec/04_import.md` (importers, pipeline, Record Live,
Bring-in hub), `spec/05_gedaechtnis_recall.md` (memory building: modes, classification, entities, facts,
lessons, notes, folders), `spec/03_datenmodell.md`, `spec/08_design_bildschirme.md` (the views). This file
only orders the work; it is updated at each stage.

Acceptance (10 Phase 3): the gold data set of 05 reaches its values; a sample of 20 real lessons is ≥ 80 %
correct; original words provably unchanged.

Standing rules: no real data to any AI without redaction and the owner's choice of provider; long runs
over real data are announced with duration and cost first. Everything is built and tested on the invented
demo record and fixtures. The three modes of 05 §2 mean the whole pipeline also runs in **No AI**; the API
and local (Ollama) paths are built behind one provider interface and tested with a fake provider.

## Stages

| # | Stage | Spec | Done when |
|---|---|---|---|
| 3.1 | Importers: the 15 kinds of phase 3 (codex_cli, gemini_cli, antigravity, cursor, windsurf, claude_export, chatgpt_export, gemini_takeout, markdown/obsidian, docx, pdf, image, csv, text, web) against the shared contract (`Parsed`, `Sniff`, `KIND`, `sniff`, `parse`); then centrally: registry, sniffing a dropped path, one generic import job, intermediate-model fields parked in `meta` | 04 §1, §2, §6, §15 | every kind's spec tests green; a mixed folder imports through one entry point |
| 3.2 | Record Live switch, Bring-in hub, Request an export + Downloads watcher, "Not mine", exclusion rules | 04 §10–§14, 08 | hub lists found sources with estimates; exclusions never store; a dropped export imports |
| 3.3 | Chunking; embeddings (No AI: bundled ONNX e5-small; local: Ollama; API) behind one provider; model change = re-embedding job | 04 §5, S10–S11, 05 §2–§3 | chunk rules of §5 tested; vectors stored; change of model re-embeds |
| 3.4 | Modes API / local / No AI, budget guard, cost estimate before large runs | 05 §2, §3 | estimate shown and confirmed before any run above the threshold |
| 3.5 | Classify (kind, space, project) | 05 §4 | gold values of §20 |
| 3.6 | Entities and facts, entity resolution, bi-temporal facts, contradictions → Inbox | 05 §5–§7 | gold values |
| 3.7 | Lessons (explicit, implicit, positive), merge, confidence | 05 §8–§9 | gold values; 20-lesson sample |
| 3.8 | Preferences, decisions, directions, dead ends, outcomes | 05 §10, §11, §13 | gold values |
| 3.9 | Notes written and updated incrementally, Markdown vault with frontmatter, Obsidian sync back as amend | 03, 05 §12 | notes cite their records; vault round trip |
| 3.10 | Auto folders, Inbox, tagging schemas with estimate and yes | 05 §17 | folders stable over re-runs |
| 3.11 | Views: Lessons, Inbox, Directions & Dead Ends, Ledger, Files, Spaces | 08 | critic on screenshots |
| 3.12 | Acceptance: gold set, lesson sample, originals unchanged, critic | 05 §20, 10 | PROGRESS phase 3 written |

Carried in from phase 2 (need phase 3 data): lens coordinates / UMAP and the Anatomy ↔ lens arrangement
(embeddings from 3.3), note and evidence in the detail column (3.9).

## Log

- **3.1 started (2026-12-03):** shared contract in `ingest/mod.rs` (`Parsed`, `Sniff` with `Sniff::of`,
  `zip` v9). Three agents build the importer families in parallel in their own worktrees: `phase3/ai-cli`,
  `phase3/ai-exports`, `phase3/files` (D-042).
- **3.1 (2026-12-03):** `phase3/ai-cli` and `phase3/ai-exports` merged (23 + 18 tests): codex_cli,
  gemini_cli, antigravity, cursor, windsurf, claude_export, chatgpt_export, gemini_takeout. Central
  follow-ups from their reports done in `store_batch` (120-s rule only across sources, versions keep
  their place, inherited times, central redaction of titles and metadata, `records.branch`, `meta.pv`,
  families from `source_kinds`). `ingest::registry`: `detect(path)` and `import_path` as the one entry.
  Still open from the reports: `conversation_versions` rows and `meta.absent_since_export` (04 §6.4),
  attachments table, live variants, `sources.status` for partially readable sources.
- **3.3 (2026-12-03):** chunking (`ingest::chunk`, rules of 04 §5, 9 unit tests) and chunk rows
  (`chunks.rs`, job `chunk` after imports and live records).
- **Second wave (2026-12-03):** five agents in their own worktrees: `phase3/files` (file importers),
  `phase3/embed`, `phase3/llm`, `phase3/rules`, `phase3/ledger-view`. Paused once on the owner's word and
  resumed.
- **Second wave merged (2026-12-03):** all five branches are in `main`.
  - `files` (3.1): markdown, obsidian, docx, pdf, image, csv, text, web. The seed got the kinds of 04
    (V0018, D-046); all sixteen path importers are in the registry; `cortex detect <path>`,
    `cortex import auto|<kind> --path`, `POST /api/import/detect`, job `import_path`.
  - `embed` (3.3): `Embedder` trait, fake and Ollama (loopback only), step `embed_pending`, model change
    with a building set, exact cosine search, int8 compaction (V0014). Job `embed` is queued after
    `chunk`; without a provider it waits as `blocked`. No bundled ONNX model yet, no `vec0` index.
  - `llm` (3.4): modes, provider interface with Anthropic / OpenAI / Ollama clients (tested against
    literal JSON only, never called), send gate, budget, estimate with confirmation, call wrapper with
    validation ladder and cache (V0015). Answers carry `record_id` next to every handle (D-047).
    No step calls the wrapper yet.
  - `rules` (3.2): exclusion rule language, store, S4 step in `store_batch`, apply job, "Not mine"
    with undo (V0016). Jobs `apply_exclusion` and `not_mine` run in the service. No endpoints or UI yet.
  - `ledger-view` (3.11): Files → Ledger page with day blocks, filters, inspector, Verify dialog;
    `GET /api/ledger/days`, `GET /api/ledger/days/{day}`. Screenshots in
    `docs/screenshots/phase3/ledger/`.
  - Closed after the merge from the reports: seal-only records get no chunks, `sources.stats` keeps
    `excluded`, tooltips and the conversation count leave out hidden and not-mine records.
- **Open inside the finished packages** (taken into the following stages): endpoints and UI for rules
  and "Not mine" (3.2 hub), "Forget them" for keep-out (needs the Forget flow of 06), bundled ONNX
  model and `vec0` index (3.3), battery pause and throttle of embedding in the service, shingle check
  against sealed texts and unknown-name detection in the send gate (3.4), Verify report export and
  live progress, `conversation_versions` rows, attachments table, live variants of the importers.
- **Third wave started (2026-12-03), three agents at most on the owner's word:** `phase3/classify`
  (3.5, 05 §4, V0019), `phase3/lessons` (3.7, 05 §8–§9, V0020), `phase3/hub` (3.2 backend: Record Live,
  discovery, hub states, export requests, Downloads watcher, endpoints for rules and "Not mine", V0021;
  discovery and watcher roots come from one injectable home, `CORTEX_DISCOVERY_HOME` keeps the
  development service on invented data). Shared foundation written first: `derive.rs` (derivation
  runs). Still to come after this wave: 3.6 entities and facts, 3.8 preferences / decisions /
  directions, 3.9 notes, 3.10 folders, the hub and memory views (3.11), acceptance (3.12).
- **Third wave, two of three merged (2026-12-03):** `hub` (3.2 backend; endpoint list in
  `docs/api/hub.md`) and `classify` (3.5; job `classify` runs after `embed`). Re-exports (04 §6.4)
  done centrally (D-048). The chain import → chunk → embed (blocked without a provider) → classify
  runs on the demo record. `lessons` (3.7) still running. Decisions in D-049.
- **Hub front end (2026-12-03):** Files → Sources is built against `docs/api/hub.md` and tried on
  the development service with its invented home (bring in, whose words, export steps, a file whose
  kind is not sure). Screenshots in `docs/screenshots/phase3/hub/`. Not built: dropping a file on the
  window (needs the Tauri file-drop API; a path field stands in), "Locate…" for a missing source, the
  menu-bar switch for Record Live (the switch is in the page head), notifications, the compact hub of
  onboarding (08 §5.34), a critic round on the page.
- **Lessons merged, fourth wave started (2026-12-03, 15:30):** chain through `merge_lessons` runs on
  the demo record (159 lessons, No AI). Six agents for 3.6, 3.8, 3.9, 3.10 and the four memory views
  (D-050).
- **Fourth wave merged (2026-12-03, until 23:42):** `facts` (3.6), `decisions` (3.8), `notes` (3.9),
  `folders` (3.10), `views-lessons` and `views-spaces` (3.11). The service chains every step after
  classification.
- **3.12 acceptance (2026-12-04, D-056):** originals unchanged proven over the whole chain
  (`tests/phase3_acceptance.rs`); gold measured for No AI and scripted answers, the API-mode targets
  wait for a provider; the 20-lesson sample waits for the owner (`scripts/lesson_sample.sh`); the critic
  round on the view screenshots was not run. Report in `docs/PROGRESS.md`.
