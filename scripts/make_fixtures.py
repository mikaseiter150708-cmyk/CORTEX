#!/usr/bin/env python3
"""Create every ingest fixture listed in spec/04 "Tests & Abnahme" under
crates/cortex-core/tests/fixtures/ingest/. All content is invented (01 §4.9 rule 1).

Usage: scripts/make_fixtures.py [--force]   (--force also re-renders images/audio)

`archive/zipslip.zip` and `archive/bomb.zip` are generated inside the tests themselves (spec says so),
so a 4 GiB expansion never sits on disk.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "fixtures"))

import ai_sources  # noqa: E402
import files  # noqa: E402
import messengers  # noqa: E402
import notes  # noqa: E402
import reading_and_secrets  # noqa: E402
from common import FX  # noqa: E402


def main() -> None:
    force = "--force" in sys.argv
    ai_sources.build()
    notes.build()
    messengers.build()
    reading_and_secrets.build()
    files.build(force)
    count = sum(1 for p in FX.rglob("*") if p.is_file())
    size = sum(p.stat().st_size for p in FX.rglob("*") if p.is_file())
    print(f"fixtures: {count} files, {size / 1024:.0f} KiB in {FX.relative_to(FX.parents[4])}")


if __name__ == "__main__":
    main()
