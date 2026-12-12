"""Recompute the test vectors TV-1..TV-7 of spec/06 with ref.py and print them as JSON.
The Rust test `vectors.rs` asserts the same values; CI compares both (spec/06 §1.12)."""
import hashlib, json, struct, sys
sys.path.insert(0, __import__("os").path.dirname(__file__))
from ref import *  # noqa: F401,F403

text = normalize("Café idea:\r\nsell proofs, not data.")
env = envelope({1: "record", 2: text, 3: "user", 4: "idea", 5: "manual"})
salt = bytes(range(32))
ch = content_hash(salt, env)
out = {"tv1_envelope": env.hex(), "tv1_content_hash": ch.hex(),
       "tv1_flipped": content_hash(salt, env[:-1] + bytes([env[-1] ^ 1])).hex()}
eid = "01KBF5W4R0000000000000000A"
e1 = entry_hash(b"\0" * 32, 1, 1796220000000000, "human", ch, "add", None, None, None, eid)
out["tv2"] = [e1.hex(), entry_hash(b"\0" * 32, 1, 1796220000000001, "human", ch, "add", None, None, None, eid).hex(),
              entry_hash(b"\0" * 32, 1, 1796220000000000, "machine", ch, "add", None, None, None, eid).hex()]
chain = [e1]
for i in range(2, 8):
    env_i = envelope({1: "record", 2: f"entry {i}"})
    ch_i = content_hash(bytes([i]) * 32, env_i)
    chain.append(entry_hash(chain[-1], i, 1796220000000000 + i * 1_000_000, "human", ch_i, "add", None, None, None, "01KBF5W4R0000000000000" + f"{i:04d}"))
out["tv3"] = [h.hex() for h in chain]
ct = [bytes.fromhex(x) for x in ["", "00", "10", "2021", "3031", "40414243", "5051525354555657", "606162636465666768696a6b6c6d6e6f"]]
out["tv4"] = {n: mth(ct[:n]).hex() for n in (3, 7, 8)}
out["tv5"] = {n: mth(chain[:n]).hex() for n in (1, 2, 3, 4, 5, 7)}
out["tv6"] = [h.hex() for h in path(2, chain[:5])]
fp = fingerprint(b"\xbb" * 32, mth(chain[:5]))
out["tv7"] = [fp.hex(), H(fp).hex()]
print(json.dumps(out, indent=1))
