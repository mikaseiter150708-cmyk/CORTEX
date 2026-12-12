#!/usr/bin/env python3
"""The connect-then-exec race of docs/SECURITY.md item 10, against a real service (D-109).

This process connects to the service's socket, forks a child that keeps the connection, and then
execs <program> (the real CORTEX.app, or a copy elsewhere). The service reads the peer's audit token
when the first request comes, so on that connection it sees the exec'd image. The child then asks:
a nonce (an image of the app gets one), and the window's token — with no proof, and with a proof
signed by a key of its own. It must never get the token.
   python3 -I scripts/exec_race.py <socket> <program> <out.json> <service-pid> [NAME=value ...]
The service is held (SIGSTOP) from before the connect until after the exec, so it accepts the
connection only when the exec'd image runs — the worst case of the race, made certain.
"""
import json
import os
import socket
import sys
import time

import signal

sock_path, program, out, service = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
env = dict(a.split("=", 1) for a in sys.argv[5:])


def ask(s, method, path, headers=None):
    head = f"{method} {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: keep-alive\r\nContent-Length: 0\r\n"
    for k, v in (headers or {}).items():
        head += f"{k}: {v}\r\n"
    s.sendall((head + "\r\n").encode())
    buf = b""
    while b"\r\n\r\n" not in buf:
        chunk = s.recv(65536)
        if not chunk:
            return 0, None
        buf += chunk
    head, body = buf.split(b"\r\n\r\n", 1)
    lines = head.decode().split("\r\n")
    status = int(lines[0].split()[1])
    length = 0
    for line in lines[1:]:
        if line.lower().startswith("content-length:"):
            length = int(line.split(":", 1)[1])
    while len(body) < length:
        body += s.recv(65536)
    try:
        return status, json.loads(body[:length] or b"null")
    except ValueError:
        return status, None


# first leave the caller's process tree (parent launchd, own session, only the given environment):
# below an AI agent's shell the service would rightly take every process for that agent
if os.fork() != 0:
    os._exit(0)
os.setsid()
if os.fork() != 0:
    os._exit(0)
os.kill(service, signal.SIGSTOP)
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.connect(sock_path)  # into the listen queue: the stopped service has not accepted it yet
if os.fork() == 0:
    time.sleep(1.0)  # the parent is the exec'd program by now
    os.kill(service, signal.SIGCONT)  # the service accepts now and reads the exec'd image's token
    time.sleep(2.0)
    res = {}
    st, n = ask(s, "POST", "/api/app/nonce")
    res["nonce"] = [st, (n or {}).get("trusted"), (n or {}).get("error", {}).get("code") if isinstance(n, dict) else None]
    st, _ = ask(s, "GET", "/api/app/token")
    res["token_without_proof"] = st
    nonce = (n or {}).get("nonce") or "00"
    # a proof made with a key that is not the pinned one (any 64-byte DER-ish value: it cannot verify)
    st, _ = ask(s, "GET", "/api/app/token", {"x-cortex-app-proof": f"{nonce}.{'30' + '44' + 'ab' * 68}"})
    res["token_with_own_proof"] = st
    st, _ = ask(s, "POST", "/api/la/challenge")
    res["la_challenge"] = st
    with open(out, "w") as f:
        json.dump(res, f)
    os._exit(0)
with open(out + ".pid", "w") as f:
    f.write(str(os.getpid()))
os.execve(program, [program], env)
