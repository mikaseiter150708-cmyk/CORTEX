#!/usr/bin/env python3
"""Start a program the way macOS starts an app the person opened: not a child of the caller (its parent
is launchd), in a session of its own, with exactly the given environment. The tests of D-109 use it
because the service rightly takes anything below an AI agent's shell for that agent.
   python3 -I scripts/orphan.py <pid-file> <program> [NAME=value ...]
ORPHAN_STDERR=<file> among the values is not passed on: the program's stderr goes to that file.
"""
import os
import sys

pid_file, program = sys.argv[1], sys.argv[2]
env = dict(a.split("=", 1) for a in sys.argv[3:])
err = env.pop("ORPHAN_STDERR", None)
if os.fork() == 0:
    os.setsid()
    if os.fork() == 0:
        with open(pid_file, "w") as f:
            f.write(str(os.getpid()))
        devnull = os.open("/dev/null", os.O_RDWR)
        for fd in (0, 1, 2):
            os.dup2(devnull, fd)
        if err:
            os.dup2(os.open(err, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600), 2)
        os.execve(program, [program], env)
    os._exit(0)
os.wait()
