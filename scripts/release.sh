#!/usr/bin/env bash
# 07 §8.7 "Pro Release": a signed, notarised, stapled CORTEX for Apple silicon (arm64 only, owner
# decision D-106) with updater artefacts.
# Everything up to the owner's identity is automatic; the script first checks that every piece
# of that identity is there and STOPS, before building or sending anything, if one is missing.
#   scripts/release.sh            check, then build, sign, notarise, staple, verify, latest.json
#   scripts/release.sh --check    only the check (nothing is built, nothing leaves this Mac)
#   scripts/release.sh --standin-compile
#                                 no identity needed: compiles the service and the app in release mode
#                                 with the stand-in team id STANDIN01, the way the release builds them
#                                 (D-109 lifted the build guard of D-072), and writes the entitlements the
#                                 signing would use. Nothing is signed, nothing leaves this Mac.
# The build is the one of scripts/bundle.sh aarch64 (same sidecars, same bundle configuration),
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

# The app's signing entitlements for team $1: the base file plus the app's own keychain access group,
# where the app keeps the key it proves itself with on every request (D-109, docs/SECURITY.md item 10).
entitlements_for() {
  local out; out="$(mktemp "${TMPDIR:-/tmp}/cortex-ent.XXXXXX").plist"
  cp app/src-tauri/entitlements.plist "$out"
  /usr/libexec/PlistBuddy -c "Add :keychain-access-groups array" \
    -c "Add :keychain-access-groups:0 string $1.app.cortex.desktop" "$out" >/dev/null
  echo "$out"
}

if [ "${1:-}" = "--standin-compile" ]; then
  set -e
  echo "== stand-in team id STANDIN01 (not a real team; nothing is signed)"
  ENT=$(entitlements_for STANDIN01)
  echo "entitlements the signing would use ($ENT):"
  plutil -p "$ENT"
  echo "== cargo check --release, the service and the app, with CORTEX_TEAM_ID=STANDIN01"
  CORTEX_TEAM_ID=STANDIN01 MACOSX_DEPLOYMENT_TARGET=13.0 CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" \
    CARGO_INCREMENTAL=0 nice -n 15 cargo check --release -p cortex -p cortex-app 2>&1 | tail -3
  echo "== the requirement the service then checks, and its own build word"
  CORTEX_TEAM_ID=STANDIN01 CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" CARGO_INCREMENTAL=0 \
    CARGO_PROFILE_DEV_DEBUG=0 nice -n 15 cargo test -p cortex --features dev-identity \
    caller::tests::a_team_build_names_its_team -- --exact 2>&1 | grep -E "test |result" || true
  rm -f "$ENT"
  echo "compiled with a stand-in team id: ok"
  exit 0
fi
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
  echo "Nothing was built, signed or sent. Until then: scripts/bundle.sh aarch64 makes an ad-hoc"
  echo "signed app and .dmg (opened with System Settings → Privacy & Security → Open Anyway)."
  exit 3
fi
[ $CHECK_ONLY -eq 1 ] && { echo "All pieces of the identity are there."; exit 0; }
set -e
VERSION=$(python3 -c 'import json;print(json.load(open("app/src-tauri/tauri.conf.json"))["version"])')
T=aarch64-apple-darwin
B="target/$T/release/bundle"
APP="$B/macos/CORTEX.app"
ID="$APPLE_SIGNING_IDENTITY"
# built into `cortex`: the app's code requirement names this team (D-066, fail closed without it)
export CORTEX_TEAM_ID="$APPLE_TEAM_ID" MACOSX_DEPLOYMENT_TARGET=13.0
[ -f crates/cortex-llm/vendor/llama.cpp/include/llama.h ] || scripts/fetch_llama_cpp.sh
echo "== front end, sidecars (Apple silicon: aarch64 only, D-106)"
(cd app && npm ci && npm run build)
scripts/build-sidecars.sh aarch64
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
# the app's own keychain access group (D-109): the key it proves itself with lives there
ENT=$(entitlements_for "$APPLE_TEAM_ID")
codesign --force --options runtime --timestamp --entitlements "$ENT" --sign "$ID" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d --entitlements - "$APP" 2>/dev/null | grep -q "$APPLE_TEAM_ID.app.cortex.desktop"
echo "== disk image (hdiutil, nothing comes to the front)"
mkdir -p "$B/dmg"
DMG="$B/dmg/CORTEX_${VERSION}_aarch64.dmg"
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
for b in cortex-app cortex cortex-verify cortex-llm; do
  a=$(lipo -archs "$M/$b"); echo "$b: $a"
  [ "$a" = arm64 ] || { echo "FAIL: $b is not arm64 only"; exit 1; }
done
echo "== updater archive of the signed, stapled app, its signature, the manifest"
tar -czf "$B/macos/CORTEX.app.tar.gz" -C "$B/macos" CORTEX.app
(cd app && npx tauri signer sign "../$B/macos/CORTEX.app.tar.gz")
node scripts/make-latest-json.mjs "$B" "$VERSION" > "$B/latest.json"
cat "$B/latest.json"
echo
echo "Done. Upload by hand (07 §8.6 'veröffentlicht wird von Hand'): $DMG, $B/macos/CORTEX.app.tar.gz(.sig), latest.json"
