"""Shared helpers for the ingest fixtures (spec/04 "Tests & Abnahme")."""
import json
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FX = ROOT / "crates/cortex-core/tests/fixtures/ingest"
ZIP_TIME = (2026, 3, 3, 21, 14, 4)  # fixed, so archives are byte-identical on every run


def wtext(path: Path, text: str, encoding: str = "utf-8") -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode(encoding))


def wjson(path: Path, obj) -> None:
    wtext(path, json.dumps(obj, ensure_ascii=False, indent=2) + "\n")


def jl(items) -> str:
    return "".join(json.dumps(i, ensure_ascii=False) + "\n" for i in items)


def zip_files(path: Path, files: dict) -> None:
    """Deterministic ZIP: fixed timestamps, sorted names, JSON for dict/list values."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name in sorted(files):
            data = files[name]
            if isinstance(data, (dict, list)):
                data = json.dumps(data, ensure_ascii=False, indent=2).encode()
            elif isinstance(data, str):
                data = data.encode()
            info = zipfile.ZipInfo(name, date_time=ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, data)
