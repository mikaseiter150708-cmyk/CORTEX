# Agents API (phase 4)

AI agents and the person's own doors to the tools. Spec: `spec/07_mcp_cli_proxy_technik.md` §2.3
(approval), §2.12 (set-up, Copy Config), §4.3 (`cortex tool`), §8.9 (Set-Up screen). Code:
`crates/cortex/src/mcp_host.rs` (approvals, tools), `crates/cortex/src/setup_api.rs` (set-up),
`crates/cortex-mcp/src/server.rs` (the one dispatcher), `app/src-tauri/src/approve.rs` (the shell's
panel). Conventions (token, errors) as in `hub.md`; every route is behind the lock (423
`CORTEX_LOCKED`).

## Approval (07 §2.3)

| Route | Body | Answer |
|---|---|---|
| `GET /api/agents` | – | `{agents: [{id, slug, display_name, vendor, locality, approval, ui_control, admin, outbound, question}], open_sessions}` (the person's own profiles `cli` and `app` are not listed) |
| `GET /api/agents/approvals` | – | `{requests: [panel]}` – the open requests, oldest first |
| `GET /api/agents/approvals/{apv}` | – | panel: `{request, client, display_name, vendor, tool, expires_at, spaces, local_only, text, reason}` |
| `POST /api/agents/approvals/{apv}` | `{decision: allow\|not_now\|never, via?, spaces?}` | `{client, approval}`; `allow` only over the Unix socket (the shell after its owner check), else 401 |
| `POST /api/agents/{slug}/revoke` | – | `{client, approval: "revoked", tokens_revoked}` (person only) |

Flow: the first call of an agent that would return record content opens a request (`agent_approvals`,
10 min) and sends the event `agent.approval_requested {request, client, display_name, reason}`. The
Claude Code hooks do the same once a day while Claude Code is not allowed (`reason: "hooks"`). The shell
(`approve.rs`) follows `GET /api/events` on the socket, shows a native panel (`NSAlert`: the panel's
`text`, buttons **Allow with Touch ID** · **Not now** · **Never**), runs
`LAContext.evaluatePolicy(.deviceOwnerAuthentication, reason)` and only after success posts
`{"decision":"allow","via":"touch_id"}` (`"password"` on a Mac without a sensor). A failed finger shows
the panel again (three rounds), nothing is sent. On every connection to the event stream and after an
unlock (`lock.state {locked:false}`) it shows the open requests, so a request made while the app was
closed (`open -g -j cortex://approve?request=…`) or locked is not lost.

## Tools through the service's door (07 §4.3 "Headless-Parität")

| Route | Body | Answer |
|---|---|---|
| `GET /api/tools` | – | `{tools: [...]}` – the `tools/list` entries of the caller's profile |
| `POST /api/tools/{name}` | the tool's input (JSON object) | the tool's `structuredContent`; errors: the HTTP status of the code and `{"error": …}` |
| `POST /api/tools/{name}?format=mcp` | same | the whole `tools/call` result: `{content, structuredContent, isError}` (+ `error` on errors) |

One dispatcher (`Mcp::dispatch`) serves `tools/call` and this route: schema check, class rules, the
handler, confirmations (`confirm.requested`), recall log, audit row in `tool_calls` (surface `cli` on
the socket, `app` with the app token). The caller is the person's own profile – `cli` on the socket,
`app` with the app token – approved, `admin`, `outbound`, `ui_control`, locality `local`. The rate limits
of 07 §2.4 apply. The test `rest_and_cli_answer_exactly_what_mcp_answers_for_every_tool` compares every
tool's answer over both doors. `cortex tool <name> [--json] '{…}'` uses `?format=mcp`: `--json` prints
`structuredContent`, the text form the first text block.

`merge_folders` takes `window:first` / `window:second` for the two folders the window shows (from
`ui.view`: selection, visible ids, view parameters); without two folders there: `INVALID_ARGUMENT`.

## Set-Up and Copy Config (07 §2.12, §8.9)

| Route | Body | Answer |
|---|---|---|
| `GET /api/agents/detect` | – | `{home, invented, agents: [{slug, name, found, found_by, config_path, connected, running}], hooks: {available, installed, settings}, setup: {completed_version}}` |
| `POST /api/agents/{slug}/config/preview` | `{transport: stdio\|http}` | `{path, diff, changed, existed}` (nothing written) |
| `POST /api/agents/{slug}/config/apply` | `{transport}` | `{path, applied, changed, backup, restart}` (person only; backup under `<record>/backups/config/<slug>/`, a `config_installs` row) |
| `POST /api/agents/{slug}/config/remove` | `{force?}` | `{path, removed, backup, diff}` (person only; only the block CORTEX wrote, else 409) |
| `GET /api/agents/{slug}/snippet?transport=` | – | `{snippet, format: shell\|json\|jsonc\|toml, target}`; HTTP makes a new client token |
| `POST /api/setup/command` | – | `{path, target, hint}`: `~/.local/bin/cortex` → `<record>/bin/cortex` (person only) |
| `PUT /api/settings/setup.completed_version` | `{value}` | `{ok, value}` (person only; no other key is writable here) |
| `POST /api/tutorial` | `{on}` | `on: true` → 409 `FEATURE_DISABLED` (the demo record is not built yet); `on: false` → `{on: false}` |

Which home: the service's discovery roots. The person's service looks in `$HOME` (and `/Applications`);
a development or test service only in `CORTEX_DISCOVERY_HOME` (`invented: true`, no process check);
a development service without it finds nothing and refuses apply and the command with 409
`FEATURE_DISABLED`. The hooks' settings file is `<claude dir>/settings.json` of the same home.
