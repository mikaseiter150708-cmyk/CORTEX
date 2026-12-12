#!/usr/bin/env bash
# The Chrome extension for the bundle (D-100): `extension/` as a folder to load unpacked and as a zip,
# both beside the app in the bundle output. Nothing is signed or sent anywhere.
#
#   scripts/pack_extension.sh [out-dir]     (default: target/release/bundle/extension)
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-target/release/bundle/extension}"
VERSION="$(sed -n 's/.*"version": *"\([0-9.]*\)".*/\1/p' extension/manifest.json | head -1)"
NAME="CORTEX-Chrome-extension"
rm -rf "$OUT/$NAME" "$OUT/$NAME-$VERSION.zip"
mkdir -p "$OUT/$NAME"
# an absolute folder (bundle.sh passes one in its staging folder): "../$OUT" copied into the checkout
OUT="$(cd "$OUT" && pwd)"
# only what Chrome loads: no tests, no hidden files
( cd extension && find . -type f ! -name '.*' ! -name '*.test.*' -print0 | xargs -0 -I{} rsync -R {} "$OUT/$NAME/" )
# what Chrome needs is there, or the bundle stops here (agent S: the first universal .dmg carried an
# empty folder)
for f in manifest.json background.js popup.html popup.js content.js; do
  [ -f "$OUT/$NAME/$f" ] || { echo "pack_extension: $f missing in $OUT/$NAME" >&2; exit 1; }
done
( cd "$OUT" && /usr/bin/ditto -c -k --norsrc --noextattr --noqtn --keepParent "$NAME" "$NAME-$VERSION.zip" )
echo "$OUT/$NAME"
echo "$OUT/$NAME-$VERSION.zip"
