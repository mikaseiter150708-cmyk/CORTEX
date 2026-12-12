#!/usr/bin/env python3
"""Check the TCP door of a running service (07 tests 1–3, 06 test 54): only 127.0.0.1, token,
Host and Origin rules. Usage: scripts/check_doors.py [home]   (default .dev-home)"""
import http.client
import json
import pathlib
import subprocess
import sys

home = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".dev-home")
port = int((home / "api.port").read_text().strip())
token = (home / "api.token").read_text().strip()


def status(path, headers):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request("GET", path, headers=headers)
    r = c.getresponse()
    body = r.read()
    return r.status, body


cases = [
    ("health without token", "/api/health", {}, 200),
    ("no token", "/api/status", {}, 401),
    ("wrong token", "/api/status", {"x-cortex-token": "abc"}, 401),
    ("token header", "/api/status", {"x-cortex-token": token}, 200),
    ("bearer", "/api/status", {"Authorization": "Bearer " + token}, 200),
    ("foreign Host", "/api/status", {"Host": "evil.com", "x-cortex-token": token}, 421),
    ("foreign Origin", "/api/status", {"Origin": "https://evil.com", "x-cortex-token": token}, 403),
    ("events without ticket", "/api/events", {}, 401),
]
ok = True
for name, path, h, want in cases:
    got, _ = status(path, h)
    good = got == want
    ok &= good
    print(("OK   " if good else "FAIL ") + f"{name}: {got} (want {want})")
s, body = status("/api/records?q=vector%20clocks&limit=5", {"x-cortex-token": token})
d = json.loads(body)
print(f"OK   search over TCP: {len(d['records'])} hits in {d['took_ms']:.2f} ms" if s == 200 else f"FAIL search {s}")
out = subprocess.run(["lsof", "-nP", "-iTCP", "-sTCP:LISTEN", "-a", "-c", "cortex"], capture_output=True, text=True).stdout
binds = sorted({l.split()[8] for l in out.splitlines()[1:]})
only_local = all(b.startswith("127.0.0.1:") for b in binds)
ok &= only_local
print(("OK   " if only_local else "FAIL ") + f"listening only on {binds}")
sys.exit(0 if ok else 1)
