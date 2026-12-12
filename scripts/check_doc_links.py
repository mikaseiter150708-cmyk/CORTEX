#!/usr/bin/env python3
"""Dead links in the docs (critic 8A G13): every Markdown link and every backticked file name in
README*.md and docs/**/*.md (not the reviews, see main) that names a picture, a film, a doc or a source file must point at a file
that exists. A name is tried against the repository root, the doc's own folder, and the screenshot
and video folders (the docs name pictures as `studio/report.png`, short for
docs/screenshots/phase8/studio/report.png). Prints each dead name with file and line; exit 1 if any.

    python3 scripts/check_doc_links.py            # all docs
    python3 scripts/check_doc_links.py docs/SUPERSET.md
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXT = r"(?:png|jpe?g|gif|mp4|mov|webm|md|json|log|csv|svg|pdf|html)"
LINK = re.compile(r"\]\(([^)\s#]+?\." + EXT + r")(?:#[^)]*)?\)")
TICK = re.compile(r"`([^`\s*?<>{}|]+?\." + EXT + r")`")
# folders a short picture or film name is read against
BASES = sorted(
    {os.path.join(ROOT, d) for d in glob.glob(os.path.join(ROOT, "docs/screenshots/*"))}
    | {os.path.join(ROOT, d) for d in glob.glob(os.path.join(ROOT, "docs/videos/*"))}
    | {os.path.join(ROOT, "docs/screenshots"), os.path.join(ROOT, "docs/videos"), os.path.join(ROOT, "docs")}
)
# names that are examples, outputs or files on the person's Mac, not files of this repository
NOT_OURS = re.compile(
    r"^(?:/|~|\$|https?:|[A-Za-z]:\\\\)|(?:^|/)(?:out|target|promo|node_modules|Application Support)/|"
    # a critic's notes in a session's scratchpad, not in the repository
    r"^critic-[\w-]+/|"
    r"(?:^|/)(?:export|ril_export|reflect-export|mems|main|Atlas|lena-graph|My Clippings|conversations|"
    r"cortex-plugin|package|manifest|catalog|tauri\.conf|latest|answers|settings|auth|credentials)\.\w+$"
)


# every picture and film by its bare name: a doc that already named the folder says `history.png`
MEDIA = {
    os.path.basename(p)
    for p in glob.glob(os.path.join(ROOT, "docs/screenshots/**/*"), recursive=True)
    + glob.glob(os.path.join(ROOT, "docs/videos/**/*"), recursive=True)
}


# every file of the repository: a doc that already named the folder says `image/whiteboard.png` for
# crates/cortex-core/tests/fixtures/ingest/image/whiteboard.png or `01_vision_prinzipien.md` for a spec
try:
    import subprocess

    TRACKED = subprocess.run(
        ["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout.splitlines()
except (OSError, subprocess.CalledProcessError):
    TRACKED = []


def exists(name: str, doc_dir: str) -> bool:
    name = name.split("#")[0]
    if "/" not in name and name in MEDIA:
        return True
    if any(t == name or t.endswith("/" + name) for t in TRACKED):
        return True
    tries = [os.path.join(ROOT, name), os.path.join(doc_dir, name)] + [os.path.join(b, name) for b in BASES]
    return any(os.path.exists(t) for t in tries)


def main(argv: list[str]) -> int:
    # docs/reviews/ is left out: a review is the record of what its critic saw, files since removed included
    files = argv or sorted(
        p
        for p in glob.glob(os.path.join(ROOT, "README*.md")) + glob.glob(os.path.join(ROOT, "docs/**/*.md"), recursive=True)
        if "/docs/reviews/" not in p
    )
    dead = 0
    for f in files:
        path = f if os.path.isabs(f) else os.path.join(ROOT, f)
        doc_dir = os.path.dirname(path)
        with open(path, encoding="utf-8") as fh:
            for n, line in enumerate(fh, 1):
                for m in list(LINK.finditer(line)) + list(TICK.finditer(line)):
                    name = m.group(1)
                    if NOT_OURS.search(name) or "/" not in name and not name.endswith((".png", ".mp4", ".md")):
                        continue
                    if not exists(name, doc_dir):
                        dead += 1
                        print(f"{os.path.relpath(path, ROOT)}:{n}: {name}")
    print(f"{dead} dead link(s)" if dead else "ok: no dead links")
    return 1 if dead else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
