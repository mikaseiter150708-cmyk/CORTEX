# CORTEX – Plan

Date: 2026-12-02 · Basis: `spec/00_START.md`, `CORTEX_Prompt.md`, `spec/10_phasen.md`, `spec/01_vision_prinzipien.md` §3–4

## 1. Architecture on one page

```
                         launchd (KeepAlive)
                               │
┌───────────── cortexd = `cortex daemon` (only writer of the record) ─────────────┐
│ cortex-core   db (SQLCipher, migrations, FTS5, sqlite-vec) · ledger · ingest ·  │
│               jobs · redact · search · memory (03–05) · recall                  │
│ cortex-tools  ToolRegistry: one definition per action → REST, MCP, CLI, App     │
│ cortex-ai     provider abstraction (API / Ollama / No AI), budget guard         │
│ cortex-mcp    rmcp server (stdio bridge + Streamable HTTP)                      │
│ cortex-proxy  memory proxy 127.0.0.1:7777                                       │
│ UDS run/cortexd.sock (CLI, hooks, MCP bridge, app Rust)                         │
│ TCP 127.0.0.1:7788 (/api, /mcp, /api/events SSE, token)                         │
└──────────────────────────────────────────────────────────────────────────────────┘
      ▲                      ▲                     ▲                    ▲
 CORTEX.app (Tauri 2)   `cortex mcp`          `cortex hook …`      `cortex …` CLI
 window, menu bar,      (stdio ⇄ UDS)         (< 300 ms, fail-open)
 Touch ID, shortcuts
 React 19 + TS strict + Vite + Zustand · three.js particle engine with own shaders
 (WebGL2 base, WebGPU compute where available) · layout workers · Director for motion

 cortex-verify: standalone checker, no dependency on cortex-core, builds on any OS.
```

Module boundaries follow `07` §8.3. Rule of the house: every UI action is a tool in the
ToolRegistry first (P11), so REST, MCP, CLI and the window all call the same code.

## 2. Order

Phases exactly as `10_phasen.md`, each closed only when the gate (`scripts/gate.sh`), the phase
tests, screenshots/videos and a fresh critic (≥ 8.0 weighted, no criterion < 6) are green:

| Phase | Content | Note |
|---|---|---|
| 0 | Plan, schema reconciliation (`03` + `03b`), repo, gates, local CI, demo generator, fixtures | now |
| 1 | Shell, SQLCipher + keychain, ledger (06 encoding + test vectors), stamps (RFC 3161 + OTS), job queue, Claude Code import, redaction, FTS | |
| 2 | Particle engine, Anatomy brain, forms, morphs, all phase-2 animations, lens/detail/histogram | |
| 3 | All importers, memory pipeline, lessons, notes, inbox | needs an AI mode for real data |
| 4 | Recall, MCP, hooks, CLI, Set Up, Your AI | |
| 5 | All ANSWERS, table builder, themes, palettes | |
| 6 | Sleep, proof export + PDF, quick capture, Write, proxy, benchmarks | |
| 7 | Security checks, backup, onboarding, menu bar, extension, .dmg, updater, demo film | |
| 8–9 | Superset | only after 1–7 pass |
| 10 | Custody (local) | |
| 11 | Marketplace platform | needs lawyers, audit, payment provider: not doable by me alone |

## 3. Decisions taken now (details in `docs/DECISIONS.md`)

- Repository root is `CORTEX/` (crates/, app/, demo/, scripts/, docs/, spec/), as in `07` §8.3.
  The first prototype is parked untouched in `CORTEX/_v1_prototype/`; crate names are kept,
  the code is written new against the spec. Its record in `~/Library/Application Support/CORTEX`
  is never opened for writing; development uses `CORTEX_HOME=CORTEX/.dev-home`.
- The logo from the prototype (`CORTEX/logo/`) is the app logo.
- E2E: Playwright against the same UI in the browser via the REST API, plus a smoke test of the
  real `.app` (WKWebView has no WebDriver), as `07` §8.5 prescribes.

## 4. Risks

| Risk | Handling |
|---|---|
| **Disk: 12 GB free (99 % full).** Rust targets, node_modules, demo record, videos need ~15–25 GB | One shared target dir, `cargo clean` of old builds, videos as short H.264; see question 1 |
| Spec size (~173k words) vs. context | Read per phase as `00_START` says; decisions in `docs/DECISIONS.md`, progress in `docs/PROGRESS.md`, checklist in `docs/CHECKLIST.md` |
| Very long run; uses a lot of your Claude limit | One agent working in sequence; critics are single short subagents; I report per phase |
| `rmcp`, Tauri plugins, WebGPU in WKWebView change fast | Versions pinned at build time, `[prüfen]` points checked against the real crates |
| 200k particles @ 60 fps in WKWebView | WebGL2 path first with LOD; WebGPU only where detected |
| No second Mac for "verify on another computer" | `cortex-verify` is built and run on Linux in a container or on another user account; see question 4 |
| Phase 11 needs people, contracts, KYC | Built up to a staging stub with invented records at most; flagged honestly |

## 5. Open questions (only real blockers; I keep working meanwhile)

1. **Disk space:** may I delete the prototype's build output `_v1_prototype/target` (2.3 GB, can be
   rebuilt any time)? Otherwise I need you to free ~15 GB.
2. **GitHub:** should CI run on GitHub Actions (needs a repo of yours)? Until then the same checks
   run locally with `scripts/gate.sh`.
3. **AI for your real record (Phase 3+):** which provider/key and which monthly limit? Until then:
   demo record and local / No-AI mode only. Nothing of yours goes out before that.
4. **Second computer** for the proof check, and an **Apple Developer ID** for signing (Phase 7):
   available? Without them I build unsigned with instructions.
5. **Public time stamps** for your real record (still open from before): stays off until you say yes.
