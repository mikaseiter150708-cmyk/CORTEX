#!/usr/bin/env bash
# 07 §8.7 "Pro Release": a signed, notarised, stapled universal CORTEX with updater artefacts.
# Everything up to the owner's identity is automatic; the script first checks that every piece
# of that identity is there and STOPS, before building or sending anything, if one is missing.
#   scripts/release.sh            check, then build, sign, notarise, staple, verify, latest.json
#   scripts/release.sh --check    only the check (nothing is built, nothing leaves this Mac)
# The build is the one of scripts/bundle.sh universal (same sidecars, same bundle configuration),
# signed with the Developer ID instead of ad hoc. docs/RELEASE.md is the owner's guide.
# Needs (07 §8.6 secrets; locally as environment variables):
#   APPLE_SIGNING_IDENTITY   "Developer ID Application: <Name> (<TEAMID>)", in the login keychain
#   APPLE_TEAM_ID            the 10-character team id
#   APPLE_API_ISSUER, APPLE_API_KEY, APPLE_API_KEY_PATH   App Store Connect API key (.p8) for notarytool
#   TAURI_SIGNING_PRIVATE_KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD   updater key (npx tauri signer generate)
#   app/src-tauri/tauri.release.conf.json without "OWNER" placeholders (identity, pubkey, endpoint)
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/.local/node/bin:$PATH"
CHECK_ONLY=0; [ "${1:-}" = "--check" ] && CHECK_ONLY=1
REL=app/src-tauri/tauri.release.conf.json
missing=()
need() { [ -n "${!1:-}" ] || missing+=("$1 is not set: $2"); }
need APPLE_SIGNING_IDENTITY "the Developer ID Application certificate's name (developer.apple.com → Certificates → + → Developer ID Application)"
need APPLE_TEAM_ID "your team id (developer.apple.com → Membership)"
need APPLE_API_ISSUER "App Store Connect → Users and Access → Integrations → App Store Connect API → Issuer ID"
need APPLE_API_KEY "the key id of that API key (role Developer)"
need APPLE_API_KEY_PATH "path to the downloaded AuthKey_<id>.p8"
need TAURI_SIGNING_PRIVATE_KEY "updater key: npx tauri signer generate -w ~/.tauri/cortex-updater.key"
need TAURI_SIGNING_PRIVATE_KEY_PASSWORD "the password chosen for that updater key"
if [ -n "${APPLE_API_KEY_PATH:-}" ] && [ ! -f "$APPLE_API_KEY_PATH" ]; then missing+=("APPLE_API_KEY_PATH points to no file"); fi
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ] && ! security find-identity -v -p codesigning | grep -qF "$APPLE_SIGNING_IDENTITY"; then
  missing+=("the certificate \"$APPLE_SIGNING_IDENTITY\" is not in the keychain (double-click the downloaded .cer, the private key must be there too)")
fi
if grep -q "OWNER" "$REL"; then
  missing+=("$REL still has OWNER placeholders: signingIdentity, plugins.updater.pubkey (the .pub of the updater key) and plugins.updater.endpoints (where latest.json will live)")
fi
if [ ${#missing[@]} -gt 0 ]; then
  echo "STOP: the release needs the owner's identity. Missing:"
  for m in "${missing[@]}"; do echo "  - $m"; done
  echo
  echo "Nothing was built, signed or sent. Until then: scripts/bundle.sh universal makes an ad-hoc"
  echo "signed app and .dmg (opened with System Settings → Privacy & Security → Open Anyway)."
  exit 3
fi
[ $CHECK_ONLY -eq 1 ] && { echo "All pieces of the identity are there."; exit 0; }
set -e
VERSION=$(python3 -c 'import json;print(json.load(open("app/src-tauri/tauri.conf.json"))["version"])')
T=universal-apple-darwin
B="target/$T/release/bundle"
APP="$B/macos/CORTEX.app"
ID="$APPLE_SIGNING_IDENTITY"
# built into `cortex`: the app's code requirement names this team (D-066, fail closed without it)
export CORTEX_TEAM_ID="$APPLE_TEAM_ID" MACOSX_DEPLOYMENT_TARGET=13.0
[ -f crates/cortex-llm/vendor/llama.cpp/include/llama.h ] || scripts/fetch_llama_cpp.sh
echo "== front end, sidecars (universal: aarch64 + x86_64, joined with lipo)"
(cd app && npm ci && npm run build)
scripts/build-sidecars.sh universal
echo "== app bundle, not yet signed (the signing below goes inside out, D-102)"
# The release configuration brings the updater's public key and address into the app. Tauri's own
# signing and updater archive are left out: Tauri would give the helper the identifier
# `cortex-llm`, while the service trusts only `app.cortex.llm` (spec 22 §7), and the archive must
# hold the signed, stapled app.
(cd app && npx tauri build --target "$T" --bundles app --no-sign \
  --config src-tauri/tauri.bundle.conf.json --config src-tauri/tauri.release.conf.json \
  --config '{"bundle":{"createUpdaterArtifacts":false}}')
M="$APP/Contents/MacOS"
echo "== sign: sidecars, helper, app (hardened runtime, secure time stamp)"
codesign --force --options runtime --timestamp --sign "$ID" "$M/cortex" "$M/cortex-verify"
codesign --force --options runtime --timestamp --identifier app.cortex.llm --sign "$ID" "$M/cortex-llm"
codesign --force --options runtime --timestamp --entitlements app/src-tauri/entitlements.plist --sign "$ID" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
echo "== disk image (hdiutil, nothing comes to the front)"
mkdir -p "$B/dmg"
DMG="$B/dmg/CORTEX_${VERSION}_universal.dmg"
STAGE=$(mktemp -d "${TMPDIR:-/tmp}/cortex-dmg.XXXXXX")
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
cp docs/INSTALL.md "$STAGE/Read me first.md"
scripts/pack_extension.sh "$STAGE/Chrome extension" >/dev/null
rm -f "$DMG"
hdiutil create -quiet -volname "CORTEX $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO "$DMG"
rm -rf "$STAGE"
codesign --sign "$ID" --timestamp "$DMG"
echo "== notarise the disk image (covers the app inside), staple both"
xcrun notarytool submit "$DMG" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" \
  --issuer "$APPLE_API_ISSUER" --wait --output-format json | tee target/notary.json
python3 -c 'import json,sys;sys.exit(0 if json.load(open("target/notary.json"))["status"]=="Accepted" else 1)' || {
  NID=$(python3 -c 'import json;print(json.load(open("target/notary.json"))["id"])')
  xcrun notarytool log "$NID" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER"
  exit 1; }
xcrun stapler staple "$APP"; xcrun stapler staple "$DMG"
xcrun stapler validate "$APP"; xcrun stapler validate "$DMG"
echo "== check (07 test 50)"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -dv "$M/cortex-llm" 2>&1 | grep -q "Identifier=app.cortex.llm"
spctl --assess --type execute -vv "$APP" 2>&1 | tee /dev/stderr | grep -q "Notarized Developer ID"
spctl --assess --type open --context context:primary-signature -vv "$DMG"
for b in cortex-app cortex cortex-verify cortex-llm; do echo "$b: $(lipo -archs "$M/$b")"; done
echo "== updater archive of the signed, stapled app, its signature, the manifest"
tar -czf "$B/macos/CORTEX.app.tar.gz" -C "$B/macos" CORTEX.app
(cd app && npx tauri signer sign "../$B/macos/CORTEX.app.tar.gz")
node scripts/make-latest-json.mjs "$B" "$VERSION" > "$B/latest.json"
cat "$B/latest.json"
echo
echo "Done. Upload by hand (07 §8.6 'veröffentlicht wird von Hand'): $DMG, $B/macos/CORTEX.app.tar.gz(.sig), latest.json"
