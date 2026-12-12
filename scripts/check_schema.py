#!/usr/bin/env python3
"""Apply all migrations to an in-memory SQLite (FTS5, STRICT) and report the first error."""
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
c = sqlite3.connect(":memory:")
c.execute("PRAGMA foreign_keys=ON")
for f in sorted((ROOT / "crates/cortex-core/migrations").glob("V*.sql")):
    try:
        c.executescript(f.read_text())
    except Exception as e:  # noqa: BLE001
        sys.exit(f"{f.name}: {e}")
tables = [r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '%fts_%_%' ORDER BY name")]
print(f"ok: {len(tables)} tables")
print(" ".join(tables))
