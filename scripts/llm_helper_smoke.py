#!/usr/bin/env python3
"""Smoke test of one `cortex-llm` helper binary (spec 22 §4), e.g. the x86_64 slice under Rosetta.

Starts the helper the way the service does (one end of a Unix socket pair as its standard input),
waits for `ready`, asks one short completion at temperature 0 and prints what came back with the
times. Nothing is written anywhere; the model file is only read (mmap). `--no-pressure-exit` is
passed (the measuring runs' switch): a shared, busy Mac often sits at memory pressure `warn`, where
the helper would end itself before it says `ready`.

    python3 scripts/llm_helper_smoke.py <helper> <model.gguf> [--arch x86_64|arm64]
"""

import json
import socket
import subprocess
import sys
import time


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__)
        return 2
    helper, model = sys.argv[1], sys.argv[2]
    arch = sys.argv[sys.argv.index("--arch") + 1] if "--arch" in sys.argv else None
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_STREAM)
    cmd = [helper, "--model", model, "--ctx", "1024", "--batch", "256", "--idle-secs", "30"]
    cmd += ["--no-pressure-exit"]
    if arch:
        cmd = ["arch", f"-{arch}"] + cmd
    t0 = time.time()
    p = subprocess.Popen(cmd, stdin=theirs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    theirs.close()
    f = ours.makefile("rwb", buffering=0)
    ready = json.loads(f.readline() or b"{}")
    t_ready = time.time() - t0
    print(f"ready after {t_ready:.1f} s: {json.dumps(ready)}")
    if ready.get("kind") != "ready":
        p.kill()
        return 1
    req = {
        "op": "complete",
        "id": 1,
        "system": "Answer with one word.",
        "messages": [{"role": "user", "content": "What colour is the sky on a clear day?"}],
        "max_tokens": 6,
        "temperature": 0.0,
        "stream": False,
    }
    t1 = time.time()
    f.write((json.dumps(req) + "\n").encode())
    answer = {}
    while True:
        line = f.readline()
        if not line:
            break
        answer = json.loads(line)
        if answer.get("kind") in ("done", "error"):
            break
    print(f"answer after {time.time() - t1:.1f} s: {json.dumps(answer)}")
    f.write(b'{"op":"shutdown"}\n')
    try:
        p.wait(timeout=20)
    except subprocess.TimeoutExpired:
        p.kill()
    ok = answer.get("kind") == "done" and bool(answer.get("text"))
    print("OK" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
