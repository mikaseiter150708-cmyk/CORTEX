#!/usr/bin/env bash
# The contents of a built .dmg as text (agent S, phase 7): mounted read-only without a Finder window
# (-nobrowse), listed with sizes, architectures and signatures, then detached.
#   scripts/dmg_listing.sh <CORTEX.dmg> [log]
set -euo pipefail
DMG="$1"
LOG="${2:-/dev/stdout}"
MNT=$(mktemp -d /tmp/cxs-dmg.XXXXXX)
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$MNT" "$DMG" >/dev/null
trap 'hdiutil detach -quiet "$MNT" || hdiutil detach -force -quiet "$MNT"; rmdir "$MNT" 2>/dev/null || true' EXIT
{
  echo "# scripts/dmg_listing.sh $(basename "$DMG") ($(date -u +%Y-%m-%dT%H:%M:%SZ))"
  echo "# image: $(du -h "$DMG" | cut -f1) · sha256 $(shasum -a 256 "$DMG" | cut -c1-16)…"
  echo "# volume: $(diskutil info "$MNT" 2>/dev/null | awk -F': *' '/Volume Name/{print $2}')"
  echo
  echo "## top level"
  # owner and group are this Mac's user: not shown
  (cd "$MNT" && ls -la | awk 'NF >= 9 { $3 = "<user>"; $4 = "<group>" } { print }')
  echo
  echo "## every file (size, path), two levels into the app"
  (cd "$MNT" && find . -maxdepth 4 -not -path './CORTEX.app/Contents/Resources/*/*' | sort | while read -r p; do
    if [ -L "$p" ]; then echo "link    $p -> $(readlink "$p")"
    elif [ -d "$p" ]; then echo "dir     $p"
    else printf '%-7s %s\n' "$(du -h "$p" | cut -f1)" "$p"; fi
  done)
  echo
  echo "## binaries"
  for b in "$MNT"/CORTEX.app/Contents/MacOS/*; do
    echo "$(basename "$b"): $(lipo -archs "$b") · minos $(otool -l "$b" | awk '/LC_BUILD_VERSION/{f=1} f&&/minos/{print $2; exit}')"
  done
  echo
  echo "## signature"
  codesign -dv "$MNT/CORTEX.app" 2>&1 | grep -E "Identifier|Format|Signature|TeamIdentifier" || true
  codesign --verify --deep --strict "$MNT/CORTEX.app" && echo "codesign --verify --deep --strict: ok"
  echo
  echo "## Chrome extension"
  (cd "$MNT" && find "Chrome extension" -type f | sort)
  unzip -l "$MNT/Chrome extension/"*.zip | tail -1
} >"$LOG"
