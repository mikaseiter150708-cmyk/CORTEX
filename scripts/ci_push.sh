#!/bin/bash
# Push a slim snapshot of a local ref to the private GitHub repo, so the Windows runner can build it.
# The snapshot leaves out the big proof films and stills and the owner's own files; local history
# is never pushed. Each snapshot is one commit on top of the last pushed one.
#
#   scripts/ci_push.sh [ref] [remote-branch]     default: HEAD -> ci/<current branch>
set -euo pipefail
cd "$(dirname "$0")/.."
REF="${1:-HEAD}"
BRANCH="${2:-ci/$(git rev-parse --abbrev-ref "$REF" | tr '/' '-')}"
REMOTE="${CI_REMOTE:-github}"
EXCLUDE="docs/videos docs/screenshots CORTEX_Prompt.md CORTEX_Spec.zip target_build1.log website"

git remote get-url "$REMOTE" >/dev/null 2>&1 || { echo "no remote '$REMOTE' (git remote add $REMOTE <url>)"; exit 1; }

IDX="$(mktemp -t cortex-ci-index)"
trap 'rm -f "$IDX"' EXIT
GIT_INDEX_FILE="$IDX" git read-tree "$REF"
for p in $EXCLUDE; do GIT_INDEX_FILE="$IDX" git rm -r -q --cached --ignore-unmatch -- "$p"; done
if [ -n "$(GIT_INDEX_FILE="$IDX" git ls-files -s | awk '$1=="120000"')" ]; then
  echo "refusing: the snapshot holds a symlink"; exit 1
fi
TREE="$(GIT_INDEX_FILE="$IDX" git write-tree)"

PARENT=""
if git fetch -q "$REMOTE" "$BRANCH" 2>/dev/null; then PARENT="$(git rev-parse FETCH_HEAD)"; fi
if [ -n "$PARENT" ] && [ "$(git rev-parse "$PARENT^{tree}")" = "$TREE" ]; then
  echo "nothing new for $REMOTE/$BRANCH"; exit 0
fi
MSG="snapshot of $(git rev-parse --short "$REF") ($(git log -1 --format=%s "$REF" | cut -c1-72))"
if [ -n "$PARENT" ]; then C="$(git commit-tree "$TREE" -p "$PARENT" -m "$MSG")"; else C="$(git commit-tree "$TREE" -m "$MSG")"; fi
git push -q "$REMOTE" "$C:refs/heads/$BRANCH"
echo "pushed $C to $REMOTE/$BRANCH"
