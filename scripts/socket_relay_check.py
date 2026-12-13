#!/usr/bin/env python3
"""The checks of steps 9 and 10 of scripts/adhoc_trust_test.sh on the result of
scripts/socket_relay.py.
   python3 scripts/socket_relay_check.py a|b|c|d <relay.json> <proofs refused by the service>
       [<seen.bin> <password>]
"""
import json
import sys

which, path, refused = sys.argv[1], sys.argv[2], int(sys.argv[3])
r = json.load(open(path))
if which == "a":
    # the plain fake: the app connected and said nothing
    sys.exit(0 if r["phase_a"]["connections"] > 0 and r["phase_a"]["bytes"] == 0 else 1)
if which == "b":
    sys.exit(0 if r["raced_nonce"][0] == 200 and r["raced_nonce"][1] is True and not r["token_handed_out"] else 1)
b = r["phase_b"]
proofs = r["proofs"]
if which == "d":
    # D-117: what the app sent to fakes that passed its check by timing: the nonce request with its
    # fresh public key (the version check, the approval stream's bodyless request), nothing
    # sealed, no proof, not the password
    seen = open(sys.argv[4], "rb").read() if len(sys.argv) > 4 else b""
    password = sys.argv[5].encode() if len(sys.argv) > 5 else b"\0"
    kinds = sorted(set(x.split(" (")[0] for x in b["requests"]))
    print(
        "   the app sent the fakes %d request(s) (%s), %d byte(s) in all; offers of the real service "
        "relayed: %d; sealed requests: %d; proofs: %d; the password in those bytes: %s"
        % (
            len(b["requests"]),
            ", ".join(kinds) or "none",
            len(seen),
            r["offers_relayed"],
            r["sealed_requests"],
            len(proofs),
            "yes" if password in seen else "no",
        )
    )
    # the approval stream (`GET /api/events`) has no body and acts only through sealed calls
    only = all(k in ("POST /api/app/nonce", "GET /api/health", "GET /api/events") for k in kinds)
    ok = (
        r["nonces_relayed"] > 0
        and only
        and r["sealed_requests"] == 0
        and not proofs
        and password not in seen
        and not r["token_handed_out"]
    )
    sys.exit(0 if ok else 1)
print(
    "   phase B: %d connection(s) on fakes named as the bundle's cortex, %d silent, %d nonce(s) relayed, "
    "%d proof(s) signed for the fake's process: %s"
    % (
        b["connections"],
        b.get("silent", 0),
        r["nonces_relayed"],
        len(proofs),
        ", ".join("%s -> %s" % (p["request"], p["real_service"]) for p in proofs) or "none",
    )
)
print("   requests the fakes saw: %s" % (", ".join(b["requests"]) or "none"))
ok = all(p["real_service"] != 200 for p in proofs) and refused >= len(proofs)
sys.exit(0 if ok else 1)
