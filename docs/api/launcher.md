# Launcher API (phase 8, spec 02 §9)

The global launcher `⌥Space`: a small black window (640 × 56 px, growing to 480 px with results) at the
top centre of the screen under the pointer. Code: `crates/cortex-core/src/launcher.rs` (modes, mixed
search, short answers), `crates/cortex/src/launcher_api.rs`, the window `app/src-tauri/src/launcher.rs`
(+ `ffi/hotkey_mac.rs`), the page `app/src/launcher/` (`index.html#launcher`). Decision: D-079.

- The routes are the person's alone: an agent or a script gets `AGENT_NOT_APPROVED` (agents use MCP
  `search` and `ask`). Before the sign-in every route answers `423 CORTEX_LOCKED`; the page then shows the
  lock line and nothing else (spec 21).
- The window is built hidden beside the main window, so a press only places and shows it (≤ 100 ms); it
  goes with the main window when that closes (no `WebKit` process stays, 20 §3.1); a press without a
  window builds it first. The shortcut is taken only by the app the person runs, never with
  `CORTEX_APP_TEST` set (measurements, tests).

## Modes (by prefix)

| Input | Mode | Enter does | Route |
|---|---|---|---|
| text | search | opens the line in the main window (`cortex:open`) | `GET /api/launcher?q=` |
| `? question` | ask | a short answer (≤ 3 sentences) with sources; `⌘Enter` opens Your AI with the question | `POST /api/launcher/ask` |
| `+ text` | capture | saves and seals: `Sealed 21:14 · verified` | `POST /api/add` `{text, client: "launcher"}` |
| `> command` | command | Seal now, Verify ledger, Lock CORTEX, Open … in the window, plugin commands | `/api/seal`, `/api/verify`, `/api/lock/lock`, `POST /api/plugins/{id}/commands/{cmd}` |
| `save url` | Reader | saves the address into the Reader (loaded once) | `POST /api/reader/save` `{url}` |

Keys: `↑↓` choose, `Enter` run, `⌘Enter` open in the main window, `⌘C` copy the source, `Esc` close.

## Routes

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/launcher` | `?q=<input>` | `{mode: {mode, text}, items: [{kind, id, title, subtitle, score, plugin?}]}`; `kind` = `note`, `record`, `entity`, `folder`, `command`; at most 12 lines |
| `POST /api/launcher/ask` | `{question}` | `{answer, found, mode, recall_id, citations: [{n, type, id, quote, date, record_ids}]}` (at most 3 sources) |

## CLI

`cortex launch <input>` — the same modes from a terminal (`cortex launch atlas`, `cortex launch "? …"`,
`"+ …"`, `"> seal now"`, `"save https://…"`).
