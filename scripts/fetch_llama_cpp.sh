#!/bin/bash
# The llama.cpp source the built-in AI's helper links (spec 22 §4, D-075): one pinned tag, checked
# against its SHA-256, unpacked into crates/cortex-llm/vendor/llama.cpp (gitignored). Nothing else is
# fetched; the build (crates/cortex-llm/build.rs) needs no CMake.
#
#   scripts/fetch_llama_cpp.sh            fetch once (does nothing when the tag is there)
set -euo pipefail
TAG="v1.1.1"
COMMIT="1579b02545274244eb159d204218d8dfab37baf0"
URL="https://github.com/ggml-org/llama.cpp/archive/refs/tags/${TAG}.tar.gz"
SHA256="fc070bab744397dba8bff7caf1b14346ff6305418da6a456ac5b74e293e4ed7b"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/crates/cortex-llm/vendor/llama.cpp"
STAMP="$DEST/.cortex-tag"
if [ -f "$STAMP" ] && [ "$(cat "$STAMP")" = "$TAG $SHA256" ]; then
  echo "llama.cpp $TAG is in place"
  exit 0
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -sSfL -o "$TMP/src.tar.gz" "$URL"
# macOS has shasum; Git Bash on Windows and most Linux have sha256sum
if command -v shasum >/dev/null 2>&1; then
  GOT="$(shasum -a 256 "$TMP/src.tar.gz" | cut -d' ' -f1)"
else
  GOT="$(sha256sum "$TMP/src.tar.gz" | cut -d' ' -f1)"
fi
if [ "$GOT" != "$SHA256" ]; then
  echo "SHA-256 mismatch for llama.cpp $TAG: $GOT (expected $SHA256)" >&2
  exit 1
fi
mkdir -p "$TMP/x"
tar -xzf "$TMP/src.tar.gz" -C "$TMP/x"
SRC="$(find "$TMP/x" -mindepth 1 -maxdepth 1 -type d | head -1)"
# only what the build reads, the licences and the notices; no examples, tools, docs or models
for d in app benches ci conversion docs examples gguf-py media models pocs tests tools; do
  rm -rf "${SRC:?}/$d"
done
rm -rf "$DEST"
mkdir -p "$(dirname "$DEST")"
mv "$SRC" "$DEST"
echo "$TAG $SHA256" > "$STAMP"
echo "llama.cpp $TAG ($COMMIT) unpacked to $DEST"
