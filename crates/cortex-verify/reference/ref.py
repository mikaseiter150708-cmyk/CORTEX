"""Normative reference for the CORTEX ledger v2 hashes (spec/06 §1.12), standard library only.
Copied verbatim from the spec; crates/cortex-verify must produce the same bytes (tests/vectors.rs)."""
import hashlib, struct, unicodedata
H = lambda b: hashlib.sha256(b).digest()
T_CONTENT = b"cortex:content:v2\x00"
T_ENTRY   = b"cortex:entry:v2\x00"
T_FP      = b"cortex:fingerprint:v2\x00"

def lp(s):
    b = s.encode() if isinstance(s, str) else s
    return struct.pack(">I", len(b)) + b
def opt_u64(v): return b"\x00" if v is None else b"\x01" + struct.pack(">Q", v)
def opt_i64(v): return b"\x00" if v is None else b"\x01" + struct.pack(">q", v)
def opt_str(v): return b"\x00" if v is None else b"\x01" + lp(v)

def normalize(t):
    if t.startswith("﻿"): t = t[1:]
    t = t.replace("\r\n", "\n").replace("\r", "\n")
    return unicodedata.normalize("NFC", t)

def envelope(fields):                      # fields: {tag: str|bytes}
    out = b"CXE2"
    for tag in sorted(fields):
        v = fields[tag]; v = v.encode() if isinstance(v, str) else v
        out += bytes([tag]) + struct.pack(">I", len(v)) + v
    return out

def content_hash(salt, env): return H(T_CONTENT + salt + env)

def entry_hash(prev, seq, sealed_us, author, ch, op, refers, reaction, claimed, entry_id):
    return H(T_ENTRY + prev + struct.pack(">Q", seq) + struct.pack(">q", sealed_us)
             + lp(author) + ch + lp(op) + opt_u64(refers) + opt_str(reaction)
             + opt_i64(claimed) + lp(entry_id))

def leaf(e):    return H(b"\x00" + e)
def node(l, r): return H(b"\x01" + l + r)

def mth(D):                                # RFC 9162 §2.1.1
    n = len(D)
    if n == 0: return H(b"")
    if n == 1: return leaf(D[0])
    k = 1
    while k * 2 < n: k *= 2
    return node(mth(D[:k]), mth(D[k:]))

def path(m, D):                            # RFC 9162 §2.1.3.1
    n = len(D)
    if n <= 1: return []
    k = 1
    while k * 2 < n: k *= 2
    if m < k: return path(m, D[:k]) + [mth(D[k:])]
    return path(m - k, D[k:]) + [mth(D[:k])]

def verify_path(index, size, leafhash, p, root):   # RFC 9162 §2.1.3.2
    if index >= size: return False
    fn, sn, r = index, size - 1, leafhash
    for c in p:
        if sn == 0: return False
        if fn & 1 or fn == sn:
            r = node(c, r)
            if not fn & 1:
                while True:
                    fn >>= 1; sn >>= 1
                    if fn & 1 or fn == 0: break
        else:
            r = node(r, c)
        fn >>= 1; sn >>= 1
    return sn == 0 and r == root

def fingerprint(block_salt, root): return H(T_FP + block_salt + root)
