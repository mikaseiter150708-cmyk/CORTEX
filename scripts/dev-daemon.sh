#!/usr/bin/env bash
# Development service: a record inside the repository (.dev-home), key file instead of keychain
# (D-019), demo corpus, and an invented home (.dev-home/home) filled from the fixtures. Discovery,
# the live watcher and the Downloads watcher look only there (CORTEX_DISCOVERY_HOME): never the real
# record, never the real home folder.
set -euo pipefail
cd "$(dirname "$0")/.."
export CORTEX_HOME="$PWD/.dev-home"
export CORTEX_KEY_SOURCE=file
export CORTEX_DEV=1
export CORTEX_DEMO_CORPUS="$PWD/demo/out/corpus.ndjson"
export CORTEX_DISCOVERY_HOME="$PWD/.dev-home/home"
# an older shell may still carry it; with CORTEX_DISCOVERY_HOME set it is not read anyway
unset CORTEX_CLAUDE_ROOT
mkdir -p "$CORTEX_HOME"
F=crates/cortex-core/tests/fixtures/ingest
H="$CORTEX_DISCOVERY_HOME"
if [ ! -d "$H" ]; then
  mkdir -p "$H/.claude" "$H/.gemini" "$H/.codeium" "$H/Downloads"
  cp -R "$F/claude_code/projects" "$H/.claude/projects"
  cp -R "$F/codex_cli" "$H/.codex"
  cp -R "$F/gemini_cli/tmp" "$H/.gemini/tmp"
  cp -R "$F/antigravity" "$H/.gemini/antigravity"
  cp -R "$F/windsurf/codeium/windsurf" "$H/.codeium/windsurf"
fi
exec "${CORTEX_BIN:-target/debug/cortex}" daemon --port "${CORTEX_API_PORT:-7798}"
