#!/usr/bin/env python3
"""Memory of the CORTEX process family (spec/20_wenig_ram.md §1).

Prints one JSON object: every process that belongs to the app with its `phys_footprint` in bytes —
the number Activity Monitor shows as "Memory". The family is

  * the service (`cortex daemon`) whose record folder is `--home`,
  * the app (`cortex-app`) started with that folder,
  * the WebKit helpers the app is responsible for (WebContent, GPU, Networking),
  * every `cortex mcp` bridge.

Read with `proc_pid_rusage`; the WebKit helpers are found through the responsible process (they are
children of launchd, not of the app). No dependencies beyond the Python of the Command Line Tools.

    python3 scripts/ram_family.py --home target/ram-home
"""
import argparse
import ctypes
import json
import os
import re
import subprocess

libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib", use_errno=True)


class RUsageInfoV2(ctypes.Structure):
    _fields_ = [
        ("ri_uuid", ctypes.c_uint8 * 16),
        ("ri_user_time", ctypes.c_uint64),
        ("ri_system_time", ctypes.c_uint64),
        ("ri_pkg_idle_wkups", ctypes.c_uint64),
        ("ri_interrupt_wkups", ctypes.c_uint64),
        ("ri_pageins", ctypes.c_uint64),
        ("ri_wired_size", ctypes.c_uint64),
        ("ri_resident_size", ctypes.c_uint64),
        ("ri_phys_footprint", ctypes.c_uint64),
        ("ri_proc_start_abstime", ctypes.c_uint64),
        ("ri_proc_exit_abstime", ctypes.c_uint64),
        ("ri_child_user_time", ctypes.c_uint64),
        ("ri_child_system_time", ctypes.c_uint64),
        ("ri_child_pkg_idle_wkups", ctypes.c_uint64),
        ("ri_child_interrupt_wkups", ctypes.c_uint64),
        ("ri_child_pageins", ctypes.c_uint64),
        ("ri_child_elapsed_abstime", ctypes.c_uint64),
        ("ri_diskio_bytesread", ctypes.c_uint64),
        ("ri_diskio_byteswritten", ctypes.c_uint64),
    ]


def footprint(pid):
    info = RUsageInfoV2()
    if libc.proc_pid_rusage(pid, 2, ctypes.byref(info)) != 0:
        return None
    return int(info.ri_phys_footprint)


def responsible(pid):
    try:
        return int(libc.responsibility_get_pid_responsible_for_pid(pid))
    except (AttributeError, OSError):
        return -1


def processes():
    out = subprocess.run(["ps", "-Ao", "pid=,command="], capture_output=True, text=True).stdout
    for line in out.splitlines():
        pid, _, cmd = line.strip().partition(" ")
        if pid.isdigit():
            yield int(pid), cmd.strip()


def parents():
    """pid -> parent pid of every process."""
    out = subprocess.run(["ps", "-Ao", "pid=,ppid="], capture_output=True, text=True).stdout
    m = {}
    for line in out.splitlines():
        a = line.split()
        if len(a) == 2 and a[0].isdigit() and a[1].isdigit():
            m[int(a[0])] = int(a[1])
    return m


def environ_has(pid, needle):
    """Whether a process of ours was started with `needle` in its environment (`ps eww`)."""
    out = subprocess.run(["ps", "eww", "-o", "command=", "-p", str(pid)], capture_output=True, text=True).stdout
    return needle in out


def family(home):
    home = os.path.realpath(home)
    marker = f"CORTEX_HOME={home}"
    found = []
    apps = []
    listing = list(processes())
    # the path of the binary may contain spaces, so the command is matched, not split
    for pid, cmd in listing:
        if re.search(r"(^|/)cortex daemon( |$)", cmd) and environ_has(pid, marker):
            found.append((pid, "service", cmd))
        elif re.search(r"(^|/)cortex mcp( |$)", cmd) and environ_has(pid, marker):
            found.append((pid, "mcp", cmd))
        elif re.search(r"(^|/)cortex-app( |$)", cmd) and environ_has(pid, marker):
            found.append((pid, "app", cmd))
            apps.append(pid)
    # spec 22 §5: the built-in AI's helper is a child of the service (its environment is empty)
    services = [pid for pid, role, _ in found if role == "service"]
    if services:
        ppid = parents()
        for pid, cmd in listing:
            if re.search(r"(^|/)cortex-llm( |$)", cmd) and ppid.get(pid) in services:
                found.append((pid, "builtin", cmd))
    if apps:
        for pid, cmd in listing:
            if "com.apple.WebKit." not in cmd:
                continue
            if responsible(pid) in apps:
                role = "web_content" if "WebContent" in cmd else "web_gpu" if ".GPU" in cmd else "web_network"
                found.append((pid, role, cmd))
    rows = []
    for pid, role, _cmd in found:
        fp = footprint(pid)
        if fp is not None:
            rows.append({"pid": pid, "role": role, "bytes": fp})
    return rows


def spawn_disclaimed(path):
    """Start a program as its own responsible process and print its pid.

    A binary started from a terminal (or from a tool inside another app) inherits that app as its
    responsible process, and so do its WebKit helpers: they could not be told apart from the
    helpers of the terminal's host. Started "disclaimed" — as LaunchServices starts an app — the
    program is responsible for itself, and its helpers name it.
    """
    attr = ctypes.c_void_p()
    libc.posix_spawnattr_init(ctypes.byref(attr))
    libc.responsibility_spawnattrs_setdisclaim(ctypes.byref(attr), 1)
    argv = (ctypes.c_char_p * 2)(path.encode(), None)
    env = [f"{k}={v}".encode() for k, v in os.environ.items()]
    envp = (ctypes.c_char_p * (len(env) + 1))(*env, None)
    # the program must not keep the caller's pipes open: its input and output go to /dev/null
    actions = ctypes.c_void_p()
    libc.posix_spawn_file_actions_init(ctypes.byref(actions))
    for fd, flags in ((0, os.O_RDONLY), (1, os.O_WRONLY), (2, os.O_WRONLY)):
        libc.posix_spawn_file_actions_addopen(ctypes.byref(actions), fd, b"/dev/null", flags, 0)
    pid = ctypes.c_int()
    rc = libc.posix_spawn(
        ctypes.byref(pid), path.encode(), ctypes.byref(actions), ctypes.byref(attr), argv, envp
    )
    libc.posix_spawn_file_actions_destroy(ctypes.byref(actions))
    libc.posix_spawnattr_destroy(ctypes.byref(attr))
    if rc != 0:
        raise SystemExit(f"posix_spawn failed: {os.strerror(rc)}")
    return pid.value


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--home")
    ap.add_argument("--spawn", help="start this program as its own responsible process, print its pid")
    args = ap.parse_args()
    if args.spawn:
        print(spawn_disclaimed(os.path.realpath(args.spawn)))
        return
    if not args.home:
        ap.error("--home is required")
    rows = family(args.home)
    print(json.dumps({"total": sum(r["bytes"] for r in rows), "processes": rows}))


if __name__ == "__main__":
    main()
