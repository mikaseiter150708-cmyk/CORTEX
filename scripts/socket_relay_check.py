#!/usr/bin/env python3
"""The checks of step 9 of scripts/adhoc_trust_test.sh on the result of scripts/socket_relay.py.
   python3 scripts/socket_relay_check.py a|b|c <relay.json> <proofs refused by the service>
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
