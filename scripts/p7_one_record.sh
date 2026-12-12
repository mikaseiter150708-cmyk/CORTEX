#!/usr/bin/env bash
# One invented demo record for every phase-7 picture and film (agent S): the phase-8 record of
# scripts/p8_one_record.sh (demo corpus; Studio/Research/Reader, Learn and Canvas seeds) in the neutral
# folder /tmp/cxs, plus the living states of phase 6 (Agent Ops and Council: POST /api/p6b/demo;
# Today, proxy, witnesses: POST /api/p6l/demo). Nothing touches the real record, the real home folder
# or the network; no user name, checkout path or worktree name can show in a picture.
#
#   scripts/p7_one_record.sh seed | service | profile | ui | living
#
# Build first (one debug build):
#   cargo build -p cortex -p cortex-demo --features cortex/test-unlock,cortex/dev-identity
set -euo pipefail
cd "$(dirname "$0")/.."
export CORTEX_P8_DIR="${CORTEX_P7_DIR:-/tmp/cxs}"
export CORTEX_API_PORT="${CORTEX_API_PORT:-7883}"
export CORTEX_DEMO_UI_PORT="${CORTEX_DEMO_UI_PORT:-5283}"
REC="$CORTEX_P8_DIR/rec"
case "${1:-}" in
  seed | service | profile | ui) exec scripts/p8_one_record.sh "$1" ;;
  living)
    token="$(cat "$REC/api.token")"
    port="$(cat "$REC/api.port")"
    post() {
      local body="${2:-}"
      [ -n "$body" ] || body='{}'
      curl -sS --max-time 900 -X POST "http://127.0.0.1:$port$1" -H "x-cortex-token: $token" \
        -H 'content-type: application/json' -d "$body" | cut -c1-300
      echo
    }
    # Agent Ops, Code Swarm and the Council's demo run (13 §2, 14 §1–2)
    post /api/p6b/demo '{}'
    # Today, strength, the proxy with one invented app, a day's traces, witnesses (rework L)
    post /api/p6l/demo '{}'
    ;;
  *)
    echo "usage: p7_one_record.sh seed|service|profile|ui|living" >&2
    exit 2
    ;;
esac
