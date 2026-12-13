#!/usr/bin/env bash
# 07 §8.5 bundle.sh, without the owner's identity: front end → sidecars → `tauri build` (app bundle,
# into target/<triple>/release/bundle/macos/CORTEX.app) → ad-hoc signature → a plain .dmg made with
# hdiutil (no Finder scripting, nothing comes to the front). Signing with a Developer ID,
# notarising and updater artefacts are scripts/release.sh, which needs the owner.
#   scripts/bundle.sh [aarch64]
# The Mac app ships for Apple silicon only (owner, D-106): every binary is arm64, macOS 13+; the
# bundle checks that with lipo before it makes the .dmg.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/.local/node/bin:$PATH"
ARCH="${1:-aarch64}"
if [ "$ARCH" != aarch64 ]; then
  echo "the Mac app ships for Apple silicon only (D-106): scripts/bundle.sh aarch64" >&2
  exit 2
fi
TRIPLE="$ARCH-apple-darwin"
VERSION=$(python3 -c 'import json;print(json.load(open("app/src-tauri/tauri.conf.json"))["version"])')

echo "== front end"
(cd app && npm run build)
echo "== sidecars ($ARCH)"
scripts/build-sidecars.sh "$ARCH"
# D-113: the service is signed first, with its own identifier, and its code hash is built into the
# app: the app talks to no other program on its socket (app/src-tauri/src/peer.rs). The bundle keeps
# this very file; the check below stops when the copy in the bundle is not it.
SVC_BIN="app/src-tauri/binaries/cortex-$TRIPLE"
codesign --force --options runtime --timestamp=none --identifier app.cortex.service --sign - "$SVC_BIN"
CORTEX_SERVICE_CDHASH=$(codesign -dvvv "$SVC_BIN" 2>&1 | awk -F= '/^CDHash=/{print $2; exit}')
[ "${#CORTEX_SERVICE_CDHASH}" = 40 ] || { echo "FAIL: no code hash for the service" >&2; exit 1; }
export CORTEX_SERVICE_CDHASH
echo "service: app.cortex.service, code hash $CORTEX_SERVICE_CDHASH (built into the app)"
echo "== app bundle"
export MACOSX_DEPLOYMENT_TARGET=13.0
(cd app && CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" nice -n 15 npx tauri build --target "$TRIPLE" \
  --bundles app --config src-tauri/tauri.bundle.conf.json --no-sign 2>&1 | tail -20)
TGT="${CARGO_TARGET_DIR:-target}"
APP="$TGT/$TRIPLE/release/bundle/macos/CORTEX.app"
[ -d "$APP" ] || { echo "no $APP"; exit 1; }

echo "== ad-hoc signature (07 §8.7 'Solange nicht notarisiert')"
# `cortex` keeps the signature made before the app was built (its code hash is in the app)
codesign --force --options runtime --timestamp=none --sign - "$APP/Contents/MacOS/cortex-verify"
IN_BUNDLE=$(codesign -dvvv "$APP/Contents/MacOS/cortex" 2>&1 | awk -F= '/^CDHash=/{print $2; exit}')
[ "$IN_BUNDLE" = "$CORTEX_SERVICE_CDHASH" ] || {
  echo "FAIL: the bundle's cortex ($IN_BUNDLE) is not the one built into the app ($CORTEX_SERVICE_CDHASH)" >&2; exit 1; }
SVC_ID=$(codesign -dv "$APP/Contents/MacOS/cortex" 2>&1 | awk -F= '/^Identifier=/{print $2; exit}')
[ "$SVC_ID" = app.cortex.service ] || { echo "FAIL: the bundle's cortex is '$SVC_ID', not app.cortex.service" >&2; exit 1; }
# the helper's own identifier (spec 22 §7). Ad hoc, the service trusts it once the person's first
# sign-in in the app pinned this very file together with the app (D-109)
codesign --force --options runtime --timestamp=none --identifier app.cortex.llm --sign - \
  "$APP/Contents/MacOS/cortex-llm"
codesign --force --options runtime --timestamp=none --entitlements app/src-tauri/entitlements.plist --sign - "$APP"
codesign --verify --deep --strict "$APP"
# Apple silicon only (D-106): one architecture in every binary
for b in cortex-app cortex cortex-verify cortex-llm; do
  a=$(lipo -archs "$APP/Contents/MacOS/$b")
  [ "$a" = arm64 ] || { echo "FAIL: $b is '$a', not arm64 only" >&2; exit 1; }
done

echo "== disk image"
DMG="$TGT/$TRIPLE/release/bundle/CORTEX_${VERSION}_${ARCH}.dmg"
STAGE=$(mktemp -d "${TMPDIR:-/tmp}/cortex-dmg.XXXXXX")
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
cp docs/INSTALL.md "$STAGE/Read me first.md" 2>/dev/null || true
# the Chrome extension (D-100): a folder to load unpacked and its zip, beside the app
scripts/pack_extension.sh "$STAGE/Chrome extension" >/dev/null
rm -f "$DMG"
hdiutil create -quiet -volname "CORTEX $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO "$DMG"
rm -rf "$STAGE"
codesign --force --timestamp=none --sign - "$DMG"
ls -lh "$DMG"; du -sh "$APP"
for b in cortex-app cortex cortex-verify cortex-llm; do echo "$b: $(lipo -archs "$APP/Contents/MacOS/$b")"; done
