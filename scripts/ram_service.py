#!/usr/bin/env python3
"""The service alone under work (spec/20_wenig_ram.md §3.2): what `scripts/ramcheck.mjs` cannot
show without the window. Starts a service of its own on an invented demo record, never the dev
service, and reads its `phys_footprint` with `scripts/ram_family.py`.

    python3 scripts/ram_service.py load    --home target/rh --port 7790 [--bin target/release/cortex]
    python3 scripts/ram_service.py snap    --home target/rh --port 7790
    python3 scripts/ram_service.py install --home target/new-folder --port 7790 [--corpus FILE]

load     two windows' worth of requests at once, twice: the snapshot of the canvas, a search per
         keystroke ("memory", "deploy", "budget", "the plan", "error": hit nums and hit list),
         excerpts, status, ledger, jobs. Prints the footprint at rest, its peak, 10 s after, what
         the service says it holds, and how it reacts to the memory-pressure stand-in.
snap     six snapshots in a row, alone (their time is not blurred by other requests).
install  `cortex demo install` of the corpus into a NEW record folder: seconds and footprint.

`--env KEY=VALUE` (repeatable) sets a variable in the service's environment, e.g.
`--env MallocSpaceEfficient=0` for the allocator's default mode.
The record folder needs a short path (Unix socket limit). Values are MiB as Activity Monitor
shows them; times are wall time through HTTP on 127.0.0.1.
"""
import argparse
import json
import os
import subprocess
import sys
import threading
import time
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "scripts"))
import ram_family  # noqa: E402

MIB = 1024 * 1024


class Service:
    def __init__(self, binary, home, port, extra):
        self.home, self.port, self.binary = home, port, binary
        os.makedirs(os.path.join(home, "home"), exist_ok=True)
        self.env = dict(
            os.environ,
            CORTEX_HOME=home,
            CORTEX_KEY_SOURCE="file",
            CORTEX_DEV="1",
            # an invented, empty home: nothing of the person is looked at
            CORTEX_DISCOVERY_HOME=os.path.join(home, "home"),
        )
        self.env.update(extra)
        self.proc = subprocess.Popen(
            [binary, "daemon", "--port", str(port)],
            env=self.env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        for _ in range(600):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=1)
                break
            except Exception:
                time.sleep(0.1)
        else:
            self.stop()
            raise SystemExit("the service did not start (is the record folder path short enough?)")
        self.token = open(os.path.join(home, "api.token")).read().strip()
        self.peak = 0.0
        self._sampling = False

    def footprint(self):
        return (ram_family.footprint(self.proc.pid) or 0) / MIB

    def sample(self):
        self._sampling = True

        def run():
            while self._sampling:
                self.peak = max(self.peak, self.footprint())
                time.sleep(0.02)

        threading.Thread(target=run, daemon=True).start()

    def call(self, path, body=None):
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=None if body is None else json.dumps(body).encode(),
            headers={"x-cortex-token": self.token, "content-type": "application/json"},
        )
        t = time.time()
        data = urllib.request.urlopen(req, timeout=120).read()
        return (time.time() - t) * 1000, data

    def stop(self):
        self._sampling = False
        self.proc.terminate()
        self.proc.wait()


def spread(values):
    v = sorted(values)
    return {
        "median": round(v[len(v) // 2], 1),
        "p95": round(v[max(0, int(len(v) * 0.95) - 1)], 1),
        "max": round(v[-1], 1),
        "n": len(v),
    }


def what_it_holds(svc, out):
    _, m = svc.call("/api/memory")
    m = json.loads(m)
    s = m["service"]
    out["api_total_mb"] = round(m["total_bytes"] / MIB, 1)
    out["sqlite_mb"] = round(s["sqlite"]["sqlite_bytes"] / MIB, 1)
    out["sqlite_peak_mb"] = round(s["sqlite"]["sqlite_peak_bytes"] / MIB, 1)
    out["heap_in_use_mb"] = round(s["heap_in_use_bytes"] / MIB, 1)
    out["readers_open"] = s["sqlite"]["readers_open"]
    out["readers_overflow"] = s["sqlite"]["readers_overflow"]
    ms, p = svc.call("/api/memory/pressure", {"level": "warn"})
    p = json.loads(p)
    out["pressure_warn"] = {
        "ms": round(ms, 1),
        "before_mb": round(p["footprint_before"] / MIB, 1),
        "after_mb": round(p["footprint_after"] / MIB, 1),
    }
    svc.call("/api/memory/pressure", {"level": "normal"})


def load(svc, snapshots_only):
    times = {}

    def rec(k, ms):
        times.setdefault(k, []).append(ms)

    def window():
        ms, _ = svc.call("/api/viz/snapshot")
        rec("snapshot_ms", ms)
        for word in ["memory", "deploy", "budget", "the plan", "error"]:
            for i in range(1, len(word) + 1):
                q = urllib.parse.quote(word[:i])
                ms, _ = svc.call(f"/api/search/nums?q={q}")
                rec("keystroke_nums_ms", ms)
                ms, b = svc.call(f"/api/records?limit=50&q={q}")
                rec("keystroke_list_ms", ms)
        ms, _ = svc.call("/api/viz/text", {"refs": [[0, n] for n in range(1, 200)]})
        rec("excerpts_ms", ms)
        for path in ["/api/status", "/api/ledger/days", "/api/blocks", "/api/jobs"]:
            svc.call(path)

    def snaps():
        for _ in range(6):
            ms, _ = svc.call("/api/viz/snapshot")
            rec("snapshot_ms", ms)

    time.sleep(6)
    out = {"rest_mb": round(svc.footprint(), 1)}
    svc.sample()
    if snapshots_only:
        snaps()
    else:
        for _ in range(2):
            ts = [threading.Thread(target=window) for _ in range(2)]
            [t.start() for t in ts]
            [t.join() for t in ts]
    time.sleep(0.2)
    out["peak_mb"] = round(svc.peak, 1)
    time.sleep(10)
    out["after_10s_mb"] = round(svc.footprint(), 1)
    for k, v in times.items():
        out[k] = spread(v)
    try:
        what_it_holds(svc, out)
    except Exception as e:  # a service built before /api/memory existed
        out["memory_route"] = f"not available ({e})"
    return out


def install(svc, corpus):
    out = {"rest_before_mb": round(svc.footprint(), 1)}
    svc.sample()
    t = time.time()
    subprocess.run(
        [svc.binary, "--timeout", "3600000", "demo", "install"],
        env=svc.env,
        check=True,
        stdout=subprocess.DEVNULL,
    )
    out["install_s"] = round(time.time() - t, 1)
    out["peak_mb"] = round(svc.peak, 1)
    time.sleep(15)
    out["after_15s_mb"] = round(svc.footprint(), 1)
    out["db_mb"] = round(os.path.getsize(os.path.join(svc.home, "cortex.db")) / MIB, 1)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("what", choices=["load", "snap", "install"])
    ap.add_argument("--home", required=True)
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--bin", default=os.path.join(ROOT, "target/release/cortex"))
    ap.add_argument("--corpus", default=os.path.join(ROOT, "target/ram-corpus-100000.ndjson"))
    ap.add_argument("--env", action="append", default=[], metavar="KEY=VALUE", help="set in the service's environment")
    a = ap.parse_args()
    if a.port == 7798:
        raise SystemExit("7798 is the dev service: measure on a port of your own")
    home = os.path.abspath(a.home)
    extra = dict(kv.split("=", 1) for kv in a.env)
    if a.what == "install":
        if os.path.exists(os.path.join(home, "cortex.db")):
            raise SystemExit(f"{home} already holds a record: an install is timed on a new folder")
        extra["CORTEX_DEMO_CORPUS"] = os.path.abspath(a.corpus)
    svc = Service(os.path.abspath(a.bin), home, a.port, extra)
    try:
        out = install(svc, a.corpus) if a.what == "install" else load(svc, a.what == "snap")
    finally:
        svc.stop()
    print(json.dumps(out))


if __name__ == "__main__":
    main()
