#!/usr/bin/env bash
# Phase screenshots of the UI states (headless Chrome against the Vite dev server, which proxies
# /api to the dev service). Output: docs/screenshots/phase1/*.png at 1440 × 900, 2×.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=docs/screenshots/phase1
mkdir -p "$OUT"
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
PROFILE="$(mktemp -d)"
trap 'rm -rf "$PROFILE"' EXIT
REC=$(CORTEX_HOME="$PWD/.dev-home" target/debug/cortex --json search vector clocks --limit 1 | python3 -c 'import json,sys;print(json.load(sys.stdin)["records"][0]["id"])')
REC2=$(CORTEX_HOME="$PWD/.dev-home" target/debug/cortex --json search merge queue --limit 1 | python3 -c 'import json,sys;print(json.load(sys.stdin)["records"][0]["id"])')
shot() { # name width height hash
  perl -e 'alarm 40; exec @ARGV' "$CHROME" --headless=new --disable-gpu --run-all-compositor-stages-before-draw --hide-scrollbars --user-data-dir="$PROFILE" \
    --force-device-scale-factor=2 --window-size="$2,$3" --virtual-time-budget=8000 \
    --screenshot="$OUT/$1.png" "http://localhost:5178/$4" >/dev/null 2>&1 || echo "timeout: $1" >&2
  echo "$OUT/$1.png"
}
shot list-1440 1440 900 "#static"
shot search-inspector-1440 1440 900 "#static&q=vector%20clocks&sel=$REC"
shot record-open-1280 1280 800 "#static&sel=$REC"
shot min-880 880 560 "#static&q=merge%20queue"
shot detail-overlay-1000 1000 700 "#static&q=merge%20queue&sel=$REC2"
shot rail-900 900 600 "#static"
shot inspector-closed-1280 1280 800 "#static&q=garden"
# the same front end in WebKit, the engine of the Tauri window, rendered off screen (no window shown)
swift scripts/webkit_shot.swift "http://localhost:5178/#static" 1440 900 "$OUT/webkit-1440.png"
# the real window only when it is on screen; a hidden or minimized window would capture blank
if ID=$(swift scripts/window_id.swift cortex-app --visible 2>/dev/null); then
  screencapture -x -o -l "$ID" "$OUT/window-1440.png" && echo "$OUT/window-1440.png"
fi

