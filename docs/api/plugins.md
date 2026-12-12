# Plugins API (phase 8, spec 02 §10, 07 §8.8)

A plugin is a folder with `cortex-plugin.json` and a bundled `main.js` (one `export default`). Code:
`crates/cortex-core/src/plugins/` (manifest, life cycle, host side of the API, runtime, the plugin
process), `crates/cortex-core/src/ffi/jsc_sys.rs` (JavaScriptCore, `sandbox_init`, `proc_pid_rusage`),
`crates/cortex/src/plugins_api.rs`, the page `app/src/plugins/` (Settings → Plugins). Types:
`crates/cortex-core/plugins/plugin-api.d.ts`; the shipped example `crates/cortex-core/plugins/weekly-digest/`.
Decision: D-079.

- **Sandbox.** Each running plugin is its own process (`cortex plugin-host`): a bare JavaScriptCore
  context (no `fetch`, no XHR, no timers, no files) locked into the macOS `pure-computation` sandbox before
  any plugin code is read — no network, no file access, no new processes. Its only door is the pipe to the
  service; every call is checked against the granted rights (`CX-PLUGIN-003 permission denied: <right>`).
  Without the sandbox the process refuses to run (`CX-PLUGIN-009`).
- **Limits.** 64 MB above the process's idle footprint, 2 s of CPU per call, 30 s per operation, 100 calls
  a second, 1,000 writes an hour. Past one, the plugin is switched off (`disabled_reason` `memory`, `cpu`,
  `rate`, `writes`, `crashed`) and the status line hears `plugin.stopped`.
- **Writes** are ledger entries `author = machine`, actor `plugin:<id>@<version>`. `notes.update` on a note
  the person owns is refused (`CX-PLUGIN-007`) and kept as an Inbox suggestion.
- **Network** only through `net.fetch`, only `https` to the declared domains (exact or `*.domain`), one
  request without redirects; refusals and sends are in `egress_log` (`plugin:<id>`), granted domains in
  What can leave this Mac.
- **Views** are HTML in a frame with `sandbox="allow-scripts"` (no same origin) and a CSP without network.
- **Life cycle.** Install → `installed` (waits for the yes) → the yes with Touch ID in the app → `enabled`
  ↔ `disabled` → removed (storage goes, what it wrote stays). Any changed file sends it back to
  `installed`; the answer names the rights and domains it adds.

## Routes (the person's; agents have none)

| Route | Body | Answer |
|---|---|---|
| `GET /api/plugins` | – | `{plugins: [Plugin + {running, registered: {commands, views, tools, importers, schedules, notices}}]}` |
| `POST /api/plugins/install` | `{path}` | `{installed: {plugin, update, widened}}` |
| `POST /api/plugins/{id}/grant` | `{files_hash, la_proof}` (Touch ID in the app, purpose `plugin:<id>:<hash>`) | `{plugin, started}` |
| `POST /api/plugins/{id}/enable` · `/disable` | – | `{plugin}` |
| `DELETE /api/plugins/{id}` | – | `{removed}` |
| `GET /api/plugins/commands` | – | `{commands: [{plugin, plugin_name, id, title}]}` |
| `POST /api/plugins/{id}/commands/{cmd}` | `{selection?}` | `{result: {ok, value} \| {ok: false, code, message} \| {ok: false, stopped, message}}` |
| `GET /api/plugins/{id}/views/{view}` | – | `{view: {id, title, html}}` |

`Plugin = {id, key, manifest, state, granted, disabled_reason, files_hash, path, installed_at, granted_at, rights}`.

## CLI

`cortex plugin [list]`, `cortex plugin install <folder>`, `cortex plugin enable|disable|remove <id>`,
`cortex plugin run <id> <command>`. The yes is given only in the app.
