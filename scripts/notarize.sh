#!/usr/bin/env bash
# 07 §8.5 manual fallback: sign, notarise and staple an already built CORTEX.app / .dmg by hand.
#   scripts/notarize.sh <CORTEX.app> [<CORTEX.dmg>]
# Needs APPLE_SIGNING_IDENTITY, APPLE_API_KEY_PATH, APPLE_API_KEY, APPLE_API_ISSUER (see release.sh);
# stops before touching anything if one is missing.
set -euo pipefail
APP="${1:?usage: notarize.sh <CORTEX.app> [<CORTEX.dmg>]}"; DMG="${2:-}"
for v in APPLE_SIGNING_IDENTITY APPLE_API_KEY_PATH APPLE_API_KEY APPLE_API_ISSUER; do
  [ -n "${!v:-}" ] || { echo "STOP: $v is not set (the owner's Apple developer identity, see scripts/release.sh)"; exit 3; }
done
ENT="$(mktemp "${TMPDIR:-/tmp}/cortex-ent.XXXXXX").plist"
cp "$(dirname "$0")/../app/src-tauri/entitlements.plist" "$ENT"
# the app's own keychain access group (D-109); APPLE_TEAM_ID must be the team of the certificate
[ -n "${APPLE_TEAM_ID:-}" ] || { echo "STOP: APPLE_TEAM_ID is not set"; exit 3; }
[[ "$APPLE_TEAM_ID" =~ ^[A-Z0-9]{10}$ ]] || { echo "STOP: APPLE_TEAM_ID is not ten uppercase letters or digits"; exit 3; }
/usr/libexec/PlistBuddy -c "Add :keychain-access-groups array" \
  -c "Add :keychain-access-groups:0 string $APPLE_TEAM_ID.app.cortex.desktop" "$ENT" >/dev/null
# the service with its own identifier: a team-built app talks only to the team's
# `app.cortex.service` (D-113)
# and its own keychain access group, where it keeps the key it proves itself with to the app (D-117)
SENT="$(mktemp "${TMPDIR:-/tmp}/cortex-svc-ent.XXXXXX").plist"; rm -f "$SENT"
/usr/libexec/PlistBuddy -c "Add :keychain-access-groups array" \
  -c "Add :keychain-access-groups:0 string $APPLE_TEAM_ID.app.cortex.service" "$SENT" >/dev/null
codesign --force --options runtime --timestamp --identifier app.cortex.service --entitlements "$SENT" \
  --sign "$APPLE_SIGNING_IDENTITY" "$APP/Contents/MacOS/cortex"
codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$APP/Contents/MacOS/cortex-verify"
# the built-in AI's helper carries its own identifier: the service trusts only that one (spec 22 §7)
codesign --force --options runtime --timestamp --identifier app.cortex.llm \
  --sign "$APPLE_SIGNING_IDENTITY" "$APP/Contents/MacOS/cortex-llm"
codesign --force --options runtime --timestamp --entitlements "$ENT" --sign "$APPLE_SIGNING_IDENTITY" "$APP"
Z=$(mktemp -d)/CORTEX.zip; ditto -c -k --keepParent "$APP" "$Z"
xcrun notarytool submit "$Z" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait
xcrun stapler staple "$APP"
if [ -n "$DMG" ]; then
  codesign --sign "$APPLE_SIGNING_IDENTITY" --timestamp "$DMG"
  xcrun notarytool submit "$DMG" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait
  xcrun stapler staple "$DMG"
fi
spctl --assess --type execute -vv "$APP"
