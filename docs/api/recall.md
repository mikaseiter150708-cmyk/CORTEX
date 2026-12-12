# Recall API (phase 4)

The recall engine and Ask. Spec: `spec/05_gedaechtnis_recall.md` §18–§19, `spec/07_mcp_cli_proxy_technik.md`
§2.8 (`recall`, `lessons_for`, `ask`, `feedback`) and §7. Code: `crates/cortex-core/src/recall/` (engine),
`crates/cortex/src/recall_api.rs` (routes). Conventions (token, errors) as in `hub.md`; all routes are
behind the lock (423 `CORTEX_LOCKED`).

## In process (MCP server, hooks, CLI)

```rust
use cortex_core::recall::{self, RecallRequest, RecallMode, Destination};
let counter = recall::tokens::Counter(recall::tokens::shared().get()?);   // cl100k, released when idle
let env = recall::Env { now_ms, caches: Some(state.caches()), embedder: None, tokens: &counter };
let answer = recall::recall(&reader, &env, &RecallRequest { query, client: "claude-code".into(), ..Default::default() })?;
recall::log::write(&writer, &req, &answer, now_ms)?;                    // after answering (§18.12)
// answer.text = the <cortex_memory> block of §18.9; recall::to_json(&answer) = the JSON of §18.9
```

- `lessons_for` = `mode: LessonsOnly` (+ `tools: ["Bash: rm -rf dist"]` for PreToolUse);
  SessionStart = `mode: Brief`, `budget_tokens: recall::BRIEF_BUDGET`, `project_hint: cwd`.
- `Destination` comes from `agent_clients.locality` when not given (`cloud`/`unknown` → remote,
  `local` → local); `app`, `ui`, `cli` are the person. Space rights: `agent_space_permissions`; without
  rows every space with `ai_access = all` plus *Unsorted*.
- Ask: `recall::ask::ask(&conn, &env, &AskRequest, model)`; `model = None` is the No-AI answer of §19.5.
  The caller logs `result.recall` with `result.request` (tool `ask`).
- Feedback: `recall::log::feedback(&writer, recall_id, helpful, &items, &violated, Some(client), now)`.

## Routes

| Route | Body | Answer |
|---|---|---|
| `POST /api/recall` | `RecallRequest`: `query`, `client` (`app`), `project` (name, `prj_` id or path), `files`, `tools`, `budget_tokens` (300–16,000, 2,000), `mode` (`full`, `lessons_only`, `brief`), `as_of` (ms), `include`, `spaces`, `session_id`, `channel`, `tool`, `format` | `RecallAnswer`: `recall_id`, `project`, `project_id`, `as_of`, `generated`, `tokens`, `latency_ms`, `degraded`, `cache_hit`, `task`, `lessons`, `preferences`, `decisions`, `dead_ends`, `context`, `hidden`, `withheld_count`, `items`, `text` |
| `POST /api/ask` | `AskRequest`: `question`, `client`, `world_knowledge`, `max_sources` (12), `budget_tokens` (8,000), `project`, `spaces`, `as_of` | `AskAnswer`: `answer`, `mode` (`extractive` today), `found`, `citations` (`n`, `type`, `id`, `quote`, `record_ids`, `date`, `claimed`, `speaker`), `uncited`, `recall_id`, `latency_ms`, `degraded` |
| `POST /api/recall-log/{id}/feedback` | `{helpful, items?: [{ref, helpful}], violated?: [les_…]}` | `{ok, strength_changes: [{ref, from, to}], violated}` |

Events: `recall.started {query (first 200 characters), client}`, `recall.finished {recall_id, items, latency_ms}`.

Mapping to 07: `recall` → `recall_id`, `packed` → `text`, `ref` → `id`. The recall id is `rcl_<ULID>`
(03 `recall_log.id`), not `recall_<n>` as the `feedback` schema of 07 writes it.

## Carry over (spec 25, D-073)

- `POST /api/tools/recall` with `{"mode": "carry_over", "source_conversation": "conv_…", "target":
  "copy"|"auto", "budget_tokens": 2500}` (the `recall` tool; `query` may be empty in this mode). The
  answer is the recall JSON plus `carry: {conversation, title, source, source_kind, resting,
  mcp_source, last_words: [rec_…], open: [dir_…]}`; `packed` is the block
  `<cortex_memory source="carry_over" conversation="conv_…" …>` with FROM, LAST WORDS, OPEN, then the
  usual sections. `target: "copy"` builds it for a cloud model whatever the caller may read. A
  conversation the caller may not read answers the bare frame and `hidden {count, reason}`.
- `GET /api/carry/suggestions` → `{conversations: [{id, title, source, source_kind, last_human_at,
  resting, mcp, space_id}], allow_copy}` — the person only (spec 23 doors).
- `GET /api/carry/{conv}/refresh` → `{plan: {conversation, steps, mode, records, tokens, cost_usd,
  suggest_wrap_up, line}}`; `POST` with `{"confirm": true}` → `{plan, queued: true, jobs: [job_…]}` —
  the person only.
- MCP: resource template `cortex://carry/{conv}` (`text/plain`, not subscribable) and prompt
  `continue_from(conversation)`; both behind the client's approval and rights.
- CLI: `cortex carry` (the list), `cortex carry <conv> [--copy] [--local] [--budget n]`; `--copy`
  needs `carry.allow_copy` (else exit 6) and writes `public.utf8-plain-text` +
  `org.nspasteboard.ConcealedType`.
