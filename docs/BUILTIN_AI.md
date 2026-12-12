# The built-in AI (spec 22)

CORTEX brings an open model that runs on the Mac itself: no Ollama, no subscription, no internet after
the one download the person starts. It is the engine `builtin` of the existing mode `local`
(`memory.local_engine`, default `builtin`; `ollama` stays the other engine). Every rule of `local`
holds unchanged: the space caps (`local_only` yes, `none` no), the send gate of 05 §2.5 with
destination `local`, the budget `free_local`, the pauses on battery and CPU load. Decisions: D-075.

## How it is built

| Part | Where |
|---|---|
| Catalogue (three RAM tiers, every field of §2, measured values) | `crates/cortex-core/assets/models/builtin_catalog.json`, read by `crates/cortex-core/src/models.rs` |
| Download (after a click only; HTTP range, `.part` → SHA-256 → rename; disk check; Time Machine exclusion) | `models::download`, job `model_download` in `crates/cortex/src/builtin_api.rs` |
| Provider (`BuiltinProvider`: grammar from the step's JSON schema, model tokenizer, streaming, temperature 0) | `crates/cortex-core/src/llm/builtin.rs` |
| Helper process `cortex-llm` (llama.cpp with Metal, Unix socket pair on stdin, sandbox without network, ends 60 s after the last request and at pressure `warn`) | `crates/cortex-llm/` |
| Runtime | llama.cpp tag `v1.1.1` (commit `1579b025`), fetched by `scripts/fetch_llama_cpp.sh` (SHA-256 pinned), built by `crates/cortex-llm/build.rs` with the `cc` crate — no CMake |
| Which job may use it | `builtin_api::job_ai`: engine `builtin`, model installed and allowed for this Mac's memory, the task meets its threshold, not on low battery or busy CPU, enough free memory |
| Eval set, gold labels, harness | `crates/cortex-core/tests/eval/builtin/*.jsonl`, `scripts/builtin_eval_cases.py`, `crates/cortex-core/src/eval_builtin.rs`, `crates/cortex-core/examples/builtin_eval.rs` |
| Results of the measuring runs | `crates/cortex-core/tests/eval/builtin/results/` (one JSON per run, every answer kept) |
| App | onboarding step 2, Settings → Models (Local engine), Settings → About (Licenses), "Model download" in What can leave this Mac, the status line |

Build the helper with the model runtime:

```text
scripts/fetch_llama_cpp.sh
CARGO_BUILD_JOBS=3 nice -n 15 cargo build --release -p cortex-llm --features cortex-llm/engine
```

Without the feature `engine` the helper builds and tests without the C++ compile (its scripted
stand-in engine, debug builds only, serves the life-cycle tests).

## Measuring a model

```text
target/release/examples/builtin_eval --helper target/release/cortex-llm \
  --model .dev-home/models/<file>.gguf --template chatml --prefix '<think>\n\n</think>\n\n' \
  --name <catalogue name> --out crates/cortex-core/tests/eval/builtin/results/<catalogue name>.json \
  [--limit 20] [--tasks classify,facts] [--kv-q8] [--batch 256] [--no-memory-check]
target/release/examples/builtin_eval --rescore crates/cortex-core/tests/eval/builtin/results/<name>.json
python3 scripts/builtin_report.py [--write-catalog]
```

Every case runs through the real call wrapper (`llm::call`: the gate, the handles, the schema check,
the quote check, the repair ladder) with the step's own system prompt, schema and context, in a
temporary record that is deleted afterwards. Only the invented cases go to the model. `--rescore`
scores the stored answers again after a label was corrected; `--no-memory-check` lets a measuring
run load the model when spec 22 §5 would make a job wait (the product never skips that check).

## The gold labels: how each task's labels were made

Measured against gold labels only (owner's decision, D-075): no API reference run, no Claude
subagent as a reference. The cases come from the demo record's invented world (`demo/src/world.rs`:
the person, the projects Atlas sync engine, Tidepool app, Drift film, Vela client site, Fieldnotes
thesis, the invented people, places and tools), in German and English, with the counts of §6:

| Task | Cases | How the labels were made | What counts as a hit |
|---|---|---|---|
| Sorting (`classify`) | 200 | 12 hand-written cases of the classify fixture (`demo/gold`), the rest from templates per kind (a question, an answer, code, an error, a decision, …) whose kind is known by construction; where the line between two kinds is soft the label allows both (an assistant's answer may be `answer` or `fact`) | per record: the model's kind is one of the allowed kinds |
| Facts (`facts`) | 120 | 6 hand-written cases (`demo/gold/facts`), 102 template sentences of one or two facts ("I work at …", "we moved to …", "for this project I use …", "I don't touch … anymore", …), 12 cases with nothing to extract | predicate equal, object similar (one contains the other or half the words shared), negation equal; the subject is not compared ("we use Blender" is the person's or her company's) |
| Lessons (`lessons`) | 80 | 31 hand-written cases (`demo/gold` G, L, N, R: corrections that are lessons, and corrections that are not — a wrong fact answered, a typo of the person, a one-off content fix), the rest from 10 lesson and 8 non-lesson templates | lesson or not; for a lesson also its polarity and one of its keywords in rule, title, correction or triggers |
| Preferences and decisions (`prefs`) | 60 | 10 hand-written cases (`demo/gold/decisions`), the rest from 8 preference, 7 decision and 6 nothing-to-extract templates | each gold preference or decision matched by one of its keywords (or by the hand-written statement); extra ones count as false |
| Notes (`notes`) | 30 | template conversations of a project (a decision, a state, a person taking over, a rejected way, an open question) with what a note must mention | no F1: a critic judges them later (§6); JSON validity is measured |
| Ask (`ask`) | 40 | six facts of the person's life per case, a question about one of them | every keyword in the answer and the right record cited (`[n]`) |

The script `scripts/builtin_eval_cases.py` writes the files (seed 22; run it again and nothing
changes). Nothing in the labels comes from a language model.

**Spot check (2026-12-04).** Before the full runs the labels of the first screening run were read
case by case where the model and the label disagreed. Corrected:

- `facts-F06`: "my landlord wrote: 'as you live in Bern …' — he mixed me up" was labelled
  `lives_in Bern`; the person lives in Basel, the landlord's mix-up is not her fact. Removed.
- Facts of goals and things owned put German phrases into English sentences ("I finally bought einen
  Mac Studio"); they are now said in the case's own language and labelled with the thing itself.
- German keywords of lessons, preferences and decisions now also name their English word (a model
  may write the rule in English for a German conversation): "monatsende" also "end of the month".
- Facts are no longer scored on the subject (see the table).

Looked at and kept: "redis haben wir verworfen" is a dead end (directions), not a decision; "the
nightly folder clusters shipped" is an outcome, not a decision; "wir arbeiten ab jetzt mit
zwei-wochen-sprints" is a decision, not a preference.

## Thresholds (D-075)

§6 asked for "≥ 85 % of the reference's F1". There is no paid reference run (owner's decision), so
each task has a fixed absolute F1 against the gold labels, set before the first measurement at about
85 % of what a strong API model reaches on cases this clear:

| Task | F1 at least |
|---|---|
| classify | 0.80 |
| facts | 0.70 |
| lessons | 0.80 |
| prefs | 0.75 |
| ask | 0.80 |

Unchanged from §6: JSON validity ≥ 99 % and quote fidelity 100 %. Quote fidelity is measured on what
the steps would store, after the call wrapper's quote check (05 §3.3) — the check must never let an
invented quote through; how often the model itself quoted right is shown as "raw quotes ok". Notes
run as "draft quality" only once a critic gives ≥ 6/10; until then they take the No-AI method.

A task below its threshold takes the No-AI method of 05 §2.2, and Settings says
"{Task}: No-AI method (built-in model not good enough yet)".

## Results

### Screening: which model (2026-12-04, M2 Pro 16 GB, 20 cases per task)

F1 against the gold labels (the first 20 cases of each task; notes and Ask were not screened for
every candidate — notes have no F1, and the runs were stopped at the notes to save hours):

| Candidate | File | Sorting | Facts | Lessons | Pref./decisions | Ask | Output speed | Beyond the model file |
|---|---|---|---|---|---|---|---|---|
| Ministral 3 3B Instruct 2512 | 2.1 GB | 0.798 | 0.267 | 0.667 | 0.846 | 0.974 | 85 tokens/s | 984 MB (`f16` cache) |
| **Qwen3.5 4B** | 2.7 GB | **0.888** | **0.708** | **0.900** | 0.692 | – | 25–44 tokens/s | 453 MB (`f16`, steps 512), **330 MB** (`q8_0`, steps 256) |
| Qwen3.5 9B | 5.7 GB | 0.865 | 0.871 | 0.750 | 0.692 | – | 13.9 tokens/s | 507 MB |

Speeds depend on what else the Mac does: the 9B and the second 4B screening ran while the Mac was at
memory pressure `warn` (5.5 and 3.2 GB free), the 3B and the 4B's full run in calmer moments (6.8 GB
free). The reports are `results/screen-ministral-3-3b.json`, `results/screen-qwen3.5-4b.log` and
`results/screen-qwen3.5-9b.log`. Choice (D-075): Qwen3.5 4B for the 8 GB tier and for 16–24 GB Macs
too — the 9B is better at facts and worse at lessons, twice as slow, and its load rule (7.3 GB free)
was never met on the reference Mac while it was measured. Ministral 3 8B was not downloaded: a dense
8B's context cache at 8,192 tokens is above 350 MB by construction. The ≥ 32 GB tier: not measured on
a reference device.

### Full run of the catalogue's model

All 530 cases, 2026-12-04 21:31 – 2026-12-05 01:59 (267 min) on the M2 Pro, 16 GB; notes measured
again 02:10 – 02:40 with the list cap (below), Ask again 2026-12-06 11:52 – 11:55 with its built-in
adaptation (below); their cases replace the first run's (the header's benchmark is the first run's):

**qwen3.5-4b** — builtin:qwen3.5-4b, 2026-12-05 00:58 UTC, Apple M2 Pro; benchmark: load 5.9 s, prompt 488 tokens/s, output 26.1 tokens/s = 20.6 words/s; helper beyond the model file (peak `phys_footprint`): 392 MB; answers 506, JSON 506/506.

| Task | Cases | F1 | JSON valid | Quotes stored ok | Raw quotes ok | s/case | Decision |
|---|---|---|---|---|---|---|---|
| classify | 200 | 0.984 | 100.0 % | – | – | 13.5 | full (F1 0.984 ≥ 0.80) |
| facts | 120 | 0.821 | 100.0 % | 100.0 % | 100.0 % | 18.9 | full (F1 0.821 ≥ 0.70) |
| lessons | 80 | 0.964 | 100.0 % | 100.0 % | 100.0 % | 10.9 | full (F1 0.964 ≥ 0.80) |
| prefs | 60 | 0.864 | 100.0 % | 100.0 % | 100.0 % | 4.9 | full (F1 0.864 ≥ 0.75) |
| notes | 30 | – | 100.0 % | – | – | 26.4 | no_ai (critic 1/10 < 6: all 30 notes hold 0 statements) |
| ask | 40 | 1.000 | 100.0 % | – | – | 4.3 | full (F1 1.000 ≥ 0.80) |

Sorting, facts, lessons, preferences and Ask pass their thresholds and run on the built-in model.
Since 2026-12-06 that includes the person's own Ask: the window's `POST /api/ask` and a notebook's
chat take the built-in model under the gates of a memory job of task `ask` (engine, chosen model,
Ask's measured quality, memory, battery, load: `builtin_api::with_ask_model`), through `llm::call`
with the shape the eval measured (`recall::ask::call_shape`, `call_shape_for` for the notebook). A
model that waits says why in the answer's `refused`; Ask on the No-AI method asks no model at all
(`builtin_tests::the_persons_ask_runs_on_the_builtin_model_under_the_job_gates`). Agents asking
through MCP (`ask` tool) still get the No-AI answer: their own model does the writing.

**List cap (D-075).** In the first run 16 of the 30 notes ran away in an open list until the token
limit (every failure ended "EOF while parsing a list at line 529"), four tries of 2–12 minutes each,
JSON 29.6 %. The note schema (05 §12.5) sets no `maxItems` on `sections` and `ops`, and it stays the
spec's text; the built-in provider now gives every list without `maxItems` a cap of 24 in the grammar
only (`llm::builtin::LIST_CAP`, `capped`), and the answer is still checked against the step's own
schema. Measured again: notes JSON 100 %, 26 s per case. The critic (phase-4 round 4, `docs/reviews/phase4_round4_criticA.md`) gave the notes 1/10: valid JSON, but all 30 notes hold 0 statements and 17 repeat section heads up to the list cap. Notes take the No-AI method (§6). JSON validity alone says nothing about a note's content.

**Ask: built-in adaptation (D-075).** First run: F1 0.530, JSON 83.3 %, 24.6 s per case. The 4B
answered the question and then retold every other item of the material with its marker (extra citations
in 15 of 40 cases, `tp 1 fp 5` in 13), and in 8 of 40 it went on repeating those items, paragraph after paragraph,
inside the answer string until the token limit (about 100 s; the call wrapper's repair try then gave a
short valid answer). The prompt `ask.v2` is checked word for word against spec 05 and stays; for the
built-in model only, `recall::ask::call_shape` (which the product's Ask and the eval both build the
call from) adds to the task "Answer only this question, in one or two sentences. Cite only the item
that states the answer. Do not mention or cite the other items." (`BUILTIN_RULE`) and gives the
answer string a `maxLength` of 400 that the grammar spells out (`BUILTIN_MAX_CHARS`, under the
grammar's 400-character limit for spelled lengths), so a runaway would end as valid JSON. Every
other provider gets the plain call (schema `maxLength` 12,000, no extra rule). Measured: first 10
cases F1 1.000, JSON 100 %, 4.4 s; all 40 F1 1.000, JSON 100 % (40 answers, no repair try), 4.3 s
per case, the longest answer 95 characters (the cap was never reached). What the eval set cannot
show: its questions each ask for one fact that one record states; questions that need several items
("what did I decide about X over the year") were not measured, and on the built-in model they now
get at most two sentences and 400 characters.

The helper's peak beyond the model file in these runs was 379–392 MB (ramcheck's `builtin_job`
measured 330 MB against §5's 350 MB). Why, and what changed: see "The helper's peak in real steps"
below.


### Spec 22 test 5: 1,000 memory calls, JSON every time

The full run holds 506 answers. The JSON run (`results/qwen3.5-4b-json.json`, 2026-12-06, helper with
the slices) ran the preference and Ask cases again, six times (`--repeat 5`, then one more round whose cases were added to the same report and the report scored again with `--rescore`), each round in a fresh scratch record so
no answer comes from a cache: 570 answers, 570 valid JSON (preferences F1 0.864, Ask F1 1.000, as in the full run). Together 1,076 calls,
all valid; `t22_05` requires at least 1,000 and every one valid. (Some cases need no model call in a
round — their record has nothing new for the step — and count 0 answers.)

**1,000 different calls (2026-12-11).** The 1,076 above repeat the same cases. To answer that, a
second run sent 1,000 calls that are all different: `scripts/builtin_distinct_cases.py --n 1000 --seed 22`
builds 1,000 classify cases of 2–8 records each, drawn from the fixed classify cases, so no input
repeats and every answer can still be scored against the gold labels. Run with the release helper,
Qwen3.5-4B, `--template chatml`, the empty think prefix, `caffeinate -i`, in three parts (201, 19
and 780 cases; the first two parts were cut by a session end and a stop, the cases go on where the
last part ended). Result: **1,000 calls, 1,000 valid JSON, F1 0.965** (tp 4,802, fp 175, fn 175),
14 s per case on a loaded Mac. Log: `docs/logs/builtin/spec22_test5_1000_distinct.log`.

The first try of this run found a real bug: the Mac slept during one call, the record clock counted
the 17 minutes of sleep as busy time, and the day's 240 minutes ran out after 176 cases. Since 6d676f6
a call cut by sleep counts only its awake time (`budget::busy_ms`).

## Memory (spec 20, spec 22 §5)

Spec 22 §5 and spec 20: "Built-in AI working: + model file + ≤ 350 MB (context cache and buffers),
back to rest 60 s after the job"; without a job 0 MB, because no process runs.

The model file is `mmap`ed: its pages belong to the file, macOS can drop them under pressure instead
of swapping, and they are not part of `phys_footprint` (spec 20's measure). So the whole growth of
the family while the helper works is what the AI holds beyond the file, and `ramcheck`'s scenario
`builtin_job` holds exactly that against 350 MB — stricter than "model + 350 MB".

`node scripts/ramcheck.mjs --profile debug --scenarios background,builtin_job --builtin-model
qwen3.5-4b --records 2000 --port 7793` (a debug service built with `--features cortex/dev-identity`,
because the benchmark is the person's route and the script's command line is a script under spec 23;
the release helper with llama.cpp through `CORTEX_LLM_HELPER`; the model file of `.dev-home/models`
as a hard link — nothing is copied or fetched). Measured 2026-12-04 on the M2 Pro, 16 GB
(docs/RAM.md, run "builtin_job (spec 22)"):

| | Value | Limit |
|---|---|---|
| Background (service only, no job) | 9 MB | 45 MB |
| Peak − rest while the benchmark job runs | 330 MB (cortex-llm alone 330 MB) | 350 MB |
| 70 s after the job | 11 MB, no `cortex-llm` | the rest value, no helper |

What the 330 MB are: the context cache of the attention layers (8,192 tokens as `q8_0`; Qwen3.5 has
attention in a quarter of its layers, the others keep a small fixed state), llama.cpp's compute
buffers for prompt steps of 256 tokens, and the tokenizer's tables. The first measurement with an
`f16` cache and steps of 512 tokens gave 453 MB; Ministral 3 3B (a cache in every layer) 984 MB.

### The helper's peak in real steps (2026-12-06, rework round 1)

The gap between ramcheck's 330 MB and the eval's 379–392 MB is not the eval's flags. Measured with
the eval tool on the same Mac (M2 Pro, 16 GB, other agents compiling), the helper sampled every
second with `footprint` (`phys_footprint` and its categories):

| Run (cases) | Helper | Settings | Steady | Peak |
|---|---|---|---|---|
| classify, notes, ask (4 each) | before | eval defaults (`f16` cache, steps 512) | – | 499 MB |
| classify, notes, ask (4 each) | before | product (`q8_0`, steps 256, catalogue) | 322 MB (bench) | 383 MB |
| classify / notes / ask (3 each, one task per run) | before | product | 322 MB | 375 MB in each |
| classify, notes (2 each) | before | product, steps 128 / 64 | – | 375 / 375 MB |
| classify, notes, ask (4 each) | after | product | 322–327 MB | 362 MB |
| classify, facts, lessons, prefs, ask (3 each) — the tasks the product runs on the model | after | product | 324–329 MB | 361 MB |

What the footprint holds (categories at the peak): 196 MB `VM_ALLOCATE` (llama.cpp's Metal buffers:
the context cache of the 8 attention layers at 8,192 tokens as `q8_0` ≈ 143 MB, the recurrent state of
the 24 delta-net layers ≈ 50 MB; allocated and touched at load, the same in every sample),
`MALLOC_SMALL` 67–92 MB (the tokenizer's 248,320 tokens and 247,587 merges as C++ strings and maps,
plus the grammar), `MALLOC_LARGE` 49–77 MB. The steady state between requests is 322–330 MB. The
peak is a short-lived heap spike while a request with a JSON grammar runs:

- **The batch size is not it** (steps 256 / 128 / 64 gave the same peak), and `--no-pressure-exit`
  only keeps the eval's helper alive under pressure; it changes no allocation.
- **ramcheck's 330 MB was the benchmark job:** a short prompt without a grammar. It never ran the
  step grammars, so it never saw the spike.
- **The grammar was judged against the whole vocabulary for every token.** llama.cpp's grammar
  sampler sat first in the chain and decoded all ~250,000 vocabulary pieces into small heap vectors
  per token (`llama_grammar_apply_impl`): +25–53 MB of short-lived memory, the 375–392 MB peaks.
  The helper now lets the chain choose and asks the grammar only about the choice (as llama.cpp's own
  common sampler does); only when it refuses does the grammar judge the best 256 candidates, the
  whole vocabulary only when none of those passes (`crates/cortex-llm/shim/cx_shim.cpp`, `cx_pick`).
  Greedy output is the same token; JSON stayed valid in every case measured (classify, facts,
  lessons, prefs, ask, notes: 100 %). Peak 375–392 → 360–365 MB.
- **What is left is the grammar's own state:** at the start of a request with a long schema (facts,
  lessons, notes) `MALLOC_SMALL` + `MALLOC_LARGE` rise by 34–36 MB for 10–40 s (grammar stacks of
  spelled-out lengths such as `char{1,400}`), then fall back to 328 MB.

After that change the product still peaked at 361 MB in the tasks it runs on the model (round 2).

### The helper's peak, round 3 (2026-12-06): 334 MB

Sampled every 0.5 s with `footprint` (total and categories) while the eval tool ran the product's
settings (`q8_0` cache, steps of 256, the catalogue's template and prefix) on the same Mac, other
agents compiling (load average 12–30):

| Run (cases) | Helper | Peak | What rose |
|---|---|---|---|
| classify, facts, lessons, prefs, ask (3 each) | round 2 (`main`) | 364 MB | — |
| facts, notes (2 each) | round 2 | 378 MB | — |
| prefs (4) | round 2 + freed heap returned (`malloc_zone_pressure_relief`) | 362–365 MB | `MALLOC_LARGE` 49 → 75 MB for the whole request, from its first token |
| prefs (4), steps of 128 / 64 | same | 360 / 362 MB | the step size is not it |
| prefs (4), no weight repacking (`use_extra_bufts = false`) | same | 362 MB | not the repacked weights either |
| prefs (4) | **slices** (below) | **332 MB** | `MALLOC_LARGE` stays at 53 MB |
| classify, facts, lessons, prefs, ask, notes (3 each) | **slices** | **334 MB** | — |
| JSON run: prefs and Ask, 6 rounds (600 cases) | **slices** | 331 MB | — |

A heap snapshot during a preference request (`heap`) held the same live allocations as one during a
classify request; the difference was freed memory the allocator kept: the grammar's judgement of the
**whole vocabulary** (llama.cpp's `llama_grammar_apply_impl` decodes every one of the ~250,000 pieces
into vectors, with arrays of 6–8 MB around them) still ran whenever none of the best 256 candidates was
allowed — the preference schema hits that at most of its keys and enum values. The helper now judges
candidates in **slices by logit, best first**: 256, then 4,096 at a time down the vocabulary, until a
slice holds an allowed token (`cortex-llm/shim/cx_shim.cpp`, `cx_pick`). For greedy decoding this is
the same token as judging all at once (the best allowed one); the grammar's working arrays stay the
size of a slice. Freed heap is also given back after each request and every 64 tokens. Scores and
JSON were unchanged in every run above (same tp/fp/fn per case as the round-2 helper).

**Spec 22 §5 holds in real steps: 334 MB peak beyond the model file** (limit 350 MB), 322–330 MB
between requests.

Before loading, the service asks for model + 1.5 GB of free and purgeable memory (4.4 GB for the 4B)
and pressure below `warn`; otherwise the job waits ("Waiting for memory", again every 2 min). On the
reference Mac under the owner's usual load (several agents, Blender, ffmpeg, Chrome) this was not met
for long stretches of the afternoon: the built-in AI then waits — it never pushes the Mac into swap.

## What is not measured

Stopped at the owner's wrap-up (2026-12-04, "langsam fertig"):

- **Spec 22 test 5 (1,000 calls):** measured — see "Spec 22 test 5" above.
- **Ask and notes in the screening:** the 4B's full run has them (notes: critic 1/10, No AI); the 9B's
  screening did not reach them.
- **A full run of the 9B** (about 5 h on this Mac) was not made; it is not in the catalogue.

- The ≥ 32 GB tier (`large`): not measured on a reference device. The catalogue has no model for it;
  such a Mac is offered the medium tier.
- The M1 8 GB reference device of spec 20: not available here. The small tier's numbers are from the
  M2 Pro; whether the brain holds 60 fps at rest on the M1 8 GB while a job runs (test 10) is open —
  the throttle that pauses between requests while the window reports < 55 fps is built and tested.
- MLX: not measured (§2 allows it as an alternative; llama.cpp met the needs, D-075).
- The notes' critic score (§6): 1/10 (phase-4 critic round 4) — notes run on the No-AI method. The eval keeps no raw answers and gives the notes no material block, so it cannot yet tell a weak model from a weak test; a better notes eval is open.
- A reference run with an API model: not done (owner's decision). The harness takes any provider; an
  owner who wants the comparison could run it with his own key — it is not built as a command and
  never part of the gate.
