#!/bin/bash
# Phase 5 stills of the themes (08 §2.2, spec/14 §4): the Brain, a Files page (Ledger) and the sign-in
# window in every theme, headless Chrome on the GPU against a dev server. The theme comes from the URL
# (`#theme=`), so the owner's saved settings are neither read for it nor changed.
#   CORTEX_UI_URL=http://localhost:5203/ scripts/shots_themes.sh [theme …]
cd "$(dirname "$0")/.."
export PATH="$HOME/.local/node/bin:$PATH"
OUT=docs/screenshots/phase5/themes
U=${CORTEX_UI_URL:-http://localhost:5178/}
mkdir -p "$OUT"
THEMES=${*:-original graphite pine ember paper high-contrast blueprint crt}
shot() { # name hash wait delay after eval
  perl -e 'alarm 150; exec @ARGV' node scripts/cdp_shot.mjs "$U#$2" "$OUT/$1.png" --size 1440x900 \
    --wait "$3" --delay "$4" --after "$5" --eval "${6:-true}" >/dev/null 2>&1 || echo "FAILED $1"
}
for t in $THEMES; do
  shot "$t-brain" "motion=full&theme=$t" 'window.__cortexReady===true' 3000 3500
  shot "$t-files" "page=ledger&motion=off&theme=$t" 'window.__cortexReady===true' 2500 1500
  # the sign-in window as the short start film leaves it (simulated lock, no record touched)
  TMP=$(mktemp -d)
  perl -e 'alarm 200; exec @ARGV' node scripts/demo.mjs startfilm --startfilm "short&theme=$t" --shots 3 --out "$TMP" >/dev/null 2>&1 \
    && mv "$TMP"/startfilm-*-3.00.png "$OUT/$t-signin.png" || echo "FAILED $t-signin"
  rm -rf "$TMP"
  echo "$t"
done
shot "blueprint-settings-appearance" "page=settings&part=appearance&motion=off&theme=blueprint" 'window.__cortexReady===true' 2500 800
shot "crt-settings-appearance" "page=settings&part=appearance&motion=off&theme=crt" 'window.__cortexReady===true' 2500 800
echo done
