#!/bin/bash
# Stills of Settings → Advanced, Memory (spec 20 §3.7) and of the status line under memory pressure
# (§3.6), headless Chrome against the dev server. The answers of GET /api/memory are the invented
# ones of app/src/settings/fixtures.ts, put in front of the page's fetch, so the stills do not
# depend on what this Mac holds right now (or on a service that has the route).
#   CORTEX_UI_URL=http://localhost:5178/ scripts/shots_ram.sh
cd "$(dirname "$0")/.."
export PATH="$HOME/.local/node/bin:$PATH"
OUT=docs/screenshots/ram
U=${CORTEX_UI_URL:-http://localhost:5178/}
mkdir -p "$OUT"
# answer /api/memory with `body` (a fixture name, or null for a service without the route), then
# make the page ask: Retry when it shows the error, else its next 2 s reading takes it
mock() {
  echo "import('/src/settings/fixtures.ts').then((f) => { const real = window.fetch.bind(window); const body = $1; window.fetch = (u, o) => String(u).endsWith('/api/memory') ? Promise.resolve(new Response(JSON.stringify(body), { status: body === null ? 404 : 200, headers: { 'Content-Type': 'application/json' } })) : real(u, o); const retry = document.querySelector('[data-page=settings] [role=alert] button'); if (retry !== null) retry.click() })"
}
shot() { # name size eval
  perl -e 'alarm 150; exec @ARGV' node scripts/cdp_shot.mjs "$U#page=settings&motion=off" "$OUT/$1.png" --size "$2" \
    --wait 'window.__cortexReady===true' --delay 3000 --eval "$3" --after 3000 >/dev/null 2>&1 || echo "FAILED $1"
}
shot settings-memory-normal 1440x900 "$(mock f.WITHIN)"
shot settings-memory-over-budget 1440x900 "$(mock f.OVER)"
shot settings-memory-error 1440x900 "$(mock null)"
shot settings-memory-small-window 880x560 "$(mock f.WITHIN)"
# the service names its pressure level in the same answer; the page takes it along (lib/pressure)
WARN=$(mock "{ ...f.WITHIN, service: { pressure: 'warn' } }")
shot status-line-saving-memory 1440x900 "$WARN"
echo done
