#!/usr/bin/env bash
# 07 §8.5 bundle.sh, without the owner's identity: front end → sidecars → `tauri build` (app bundle,
# into target/<triple>/release/bundle/macos/CORTEX.app) → ad-hoc signature → a plain .dmg made with
# hdiutil (no Finder scripting, nothing comes to the front). Signing with a Developer ID,
# notarising and updater artefacts are scripts/release.sh, which needs the owner.
#   scripts/bundle.sh [aarch64|x86_64|universal]   (default: this Mac's architecture)
# universal = arm64 + x86_64 in every binary (lipo; the Intel half of the built-in AI runs on the
# CPU, D-102), the form the release has.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/.local/node/bin:$PATH"
ARCH="${1:-$(uname -m | sed 's/arm64/aarch64/')}"
TRIPLE="$ARCH-apple-darwin"
[ "$ARCH" = universal ] && TRIPLE=universal-apple-darwin
VERSION=$(python3 -c 'import json;print(json.load(open("app/src-tauri/tauri.conf.json"))["version"])')

echo "== front end"
(cd app && npm run build)
echo "== sidecars ($ARCH)"
scripts/build-sidecars.sh "$ARCH"
echo "== app bundle"
export MACOSX_DEPLOYMENT_TARGET=13.0
(cd app && CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" nice -n 15 npx tauri build --target "$TRIPLE" \
  --bundles app --config src-tauri/tauri.bundle.conf.json --no-sign 2>&1 | tail -20)
APP="target/$TRIPLE/release/bundle/macos/CORTEX.app"
[ -d "$APP" ] || { echo "no $APP"; exit 1; }

echo "== ad-hoc signature (07 §8.7 'Solange nicht notarisiert')"
for b in "$APP/Contents/MacOS/cortex" "$APP/Contents/MacOS/cortex-verify"; do
  codesign --force --options runtime --timestamp=none --sign - "$b"
done
# the helper's own identifier (spec 22 §7); ad hoc it is still not trusted: the service trusts a
# helper only under the owner's Developer ID team (D-066), so the built-in AI waits for release.sh
codesign --force --options runtime --timestamp=none --identifier app.cortex.llm --sign - \
  "$APP/Contents/MacOS/cortex-llm"
codesign --force --options runtime --timestamp=none --entitlements app/src-tauri/entitlements.plist --sign - "$APP"
codesign --verify --deep --strict "$APP"

echo "== disk image"
DMG="target/$TRIPLE/release/bundle/CORTEX_${VERSION}_${ARCH}.dmg"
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
