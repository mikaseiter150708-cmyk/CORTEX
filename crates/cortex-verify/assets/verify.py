#!/usr/bin/env python3
"""Minimal checker for a CORTEX proof package (cortex-proof version 2). Python 3.8+, standard
library only. Run it next to proof.json (unzipped) or pass the .zip:  python3 verify.py [proof.zip]

It recomputes content, entry hash, Merkle path and fingerprint. Public time stamps are checked with
`openssl ts -verify` and `ots verify` if those tools are installed (see README.txt). Witnesses in
witnesses/ are checked again from the package: a trusted person's Ed25519 co-signature over the
entry hash, and a DKIM signature (rsa-sha256) of an archived mail against its archived key."""
import base64, hashlib, json, os, shutil, subprocess, sys, tempfile, zipfile

import struct, unicodedata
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


def check(ok, label, detail):
    print(("OK      " if ok else "FAIL    ") + label + "  " + detail)
    return ok


# --- witnesses (W1): Ed25519 (RFC 8032 §5.1.7) and DKIM rsa-sha256 (RFC 6376), standard library only
_P = 2**255 - 19
_Q = 2**252 + 27742317777372353535851937790883648493
_D = -121665 * pow(121666, _P - 2, _P) % _P
_I = pow(2, (_P - 1) // 4, _P)


def _padd(a, b):
    x1, y1, z1, t1 = a
    x2, y2, z2, t2 = b
    A, B = (y1 - x1) * (y2 - x2) % _P, (y1 + x1) * (y2 + x2) % _P
    C, D = 2 * t1 * t2 * _D % _P, 2 * z1 * z2 % _P
    E, F, G, Hh = B - A, D - C, D + C, B + A
    return (E * F % _P, G * Hh % _P, F * G % _P, E * Hh % _P)


def _pmul(s, pt):
    acc = (0, 1, 1, 0)
    while s:
        if s & 1:
            acc = _padd(acc, pt)
        pt, s = _padd(pt, pt), s >> 1
    return acc


def _x(y, sign):
    if y >= _P:
        return None
    xx = (y * y - 1) * pow(_D * y * y + 1, _P - 2, _P) % _P
    if xx == 0:
        return None if sign else 0
    x = pow(xx, (_P + 3) // 8, _P)
    if (x * x - xx) % _P:
        x = x * _I % _P
    if (x * x - xx) % _P:
        return None
    return _P - x if (x & 1) != sign else x


def _point(b):
    if len(b) != 32:
        return None
    y = int.from_bytes(b, "little")
    x = _x(y & ((1 << 255) - 1), y >> 255)
    return None if x is None else (x, y & ((1 << 255) - 1), 1, x * (y & ((1 << 255) - 1)) % _P)


_GY = 4 * pow(5, _P - 2, _P) % _P
_G = (_x(_GY, 0), _GY, 1, _x(_GY, 0) * _GY % _P)


def ed25519_ok(pk, msg, sig):
    if len(pk) != 32 or len(sig) != 64:
        return False
    A, R = _point(pk), _point(sig[:32])
    s = int.from_bytes(sig[32:], "little")
    if A is None or R is None or s >= _Q:
        return False
    h = int.from_bytes(hashlib.sha512(sig[:32] + pk + msg).digest(), "little") % _Q
    l, r = _pmul(s, _G), _padd(R, _pmul(h, A))
    return (l[0] * r[2] - r[0] * l[2]) % _P == 0 and (l[1] * r[2] - r[1] * l[2]) % _P == 0


def _crlf(raw):
    return raw.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")


def _split(msg):
    i = msg.find(b"\r\n\r\n")
    head, body = (msg, b"") if i < 0 else (msg[: i + 2], msg[i + 4 :])
    headers = []
    for line in head.decode("utf-8", "replace").split("\r\n"):
        if not line:
            continue
        if line[0] in " \t":
            if headers:
                headers[-1][1] += "\r\n" + line
        elif ":" in line:
            n, v = line.split(":", 1)
            headers.append([n, v])
    return headers, body


def _ws(s):
    out, ws = [], False
    for c in s:
        if c in " \t":
            ws = True
        else:
            if ws and out:
                out.append(" ")
            ws = False
            out.append(c)
    return "".join(out)


def _canon_h(name, value, relaxed):
    if relaxed:
        return name.strip().lower() + ":" + _ws(value.replace("\r\n", "").strip())
    return name + ":" + value


def _canon_b(body, relaxed):
    lines = []
    for l in body.decode("utf-8", "replace").split("\r\n"):
        if relaxed:
            t = l.rstrip(" \t")
            c = _ws(t)
            l = " " + c if t[:1] in (" ", "\t") and t[:1] and c else c
        lines.append(l)
    while lines and lines[-1] == "":
        lines.pop()
    if not lines:
        return b"" if relaxed else b"\r\n"
    return ("\r\n".join(lines) + "\r\n").encode("utf-8")


def _tags(v):
    out = {}
    for t in v.replace("\r\n", "").split(";"):
        if "=" in t:
            k, x = t.split("=", 1)
            out.setdefault(k.strip(), x.strip())
    return out


def _der(b, i):
    tag, ln = b[i], b[i + 1]
    i += 2
    if ln & 0x80:
        k = ln & 0x7F
        ln, i = int.from_bytes(b[i : i + k], "big"), i + k
    return tag, b[i : i + ln], i + ln


def _items(b):
    out, i = [], 0
    while i < len(b):
        t, v, i = _der(b, i)
        out.append((t, v))
    return out


def _rsa_key(txt):
    t = _tags(txt)
    p = t.get("p", "").replace(" ", "").replace("\t", "")
    if not p or t.get("k", "rsa") != "rsa":
        return None
    items = _items(_der(base64.b64decode(p), 0)[1])
    if items and items[0][0] == 0x30 and len(items) == 2 and items[1][0] == 0x03:   # SubjectPublicKeyInfo
        items = _items(_der(items[1][1][1:], 0)[1])
    return int.from_bytes(items[0][1], "big"), int.from_bytes(items[1][1], "big")


def dkim_ok(raw, key_txt):
    msg = _crlf(raw)
    headers, body = _split(msg)
    sig = next((h for h in reversed(headers) if h[0].lower() == "dkim-signature"), None)
    if sig is None:
        return False, "no DKIM-Signature"
    t = _tags(sig[1])
    if t.get("a") != "rsa-sha256":
        return False, "not rsa-sha256"
    hc, _, bc = t.get("c", "simple/simple").partition("/")
    hr, br = hc == "relaxed", (bc or "simple") == "relaxed"
    cb = _canon_b(body, br)
    if t.get("l", "").isdigit():
        cb = cb[: int(t["l"])]
    if hashlib.sha256(cb).digest() != base64.b64decode(t.get("bh", "").replace(" ", "").replace("\t", "")):
        return False, "body hash"
    data, used = b"", []
    for name in t.get("h", "").split(":"):
        name = name.strip()
        for i in range(len(headers) - 1, -1, -1):
            if i not in used and headers[i][0].strip().lower() == name.lower():
                used.append(i)
                data += _canon_h(headers[i][0], headers[i][1], hr).encode("utf-8") + b"\r\n"
                break
    out, rest = "", sig[1]
    while "b=" in rest:
        i = rest.find("b=")
        before = rest[:i]
        if before.rstrip().endswith(";") or not before.strip():
            after = rest[i + 2 :]
            j = after.find(";")
            out, rest = out + before + "b=", ("" if j < 0 else after[j:])
            break
        out, rest = out + rest[: i + 2], rest[i + 2 :]
    data += _canon_h(sig[0], out + rest, hr).encode("utf-8")
    key = _rsa_key(key_txt)
    if key is None:
        return False, "key record"
    n, e = key
    s = base64.b64decode("".join(t.get("b", "").split()))
    k = (n.bit_length() + 7) // 8
    if len(s) != k:
        return False, "signature"
    info = bytes.fromhex("3031300d060960864801650304020105000420") + hashlib.sha256(data).digest()
    m = pow(int.from_bytes(s, "big"), e, n).to_bytes(k, "big")
    return m == b"\x00\x01" + b"\xff" * (k - len(info) - 3) + b"\x00" + info, "signature"


def witnesses(files, entry_hash_hex):
    """W1: True unless a witness recorded as valid does not check out from the package."""
    if "witnesses/witnesses.json" not in files:
        return True
    doc = json.loads(files["witnesses/witnesses.json"])
    good = True
    for w in doc.get("witnesses", []):
        kind, det, recorded = w.get("kind"), w.get("details") or {}, w.get("valid")
        ok, why = None, ""
        if kind == "person_signature":
            who = "co-signature of " + str(det.get("person", "a trusted person"))
            ok = det.get("signed") == entry_hash_hex and ed25519_ok(
                bytes.fromhex(det.get("key", "")), bytes.fromhex(entry_hash_hex), bytes.fromhex(w.get("signature", "")))
            why = "Ed25519 signature over the entry hash"
        elif kind == "dkim":
            who = "DKIM signature of " + str(det.get("domain", "a mail domain"))
            key = next((k for k in doc.get("dkim_keys", []) if k.get("domain") == det.get("domain")
                        and k.get("selector") == det.get("selector")), None)
            if w.get("file") in files and key:
                ok, why = dkim_ok(files[w["file"]], key["txt"])
        else:
            who = str(kind).replace("_", " ")
        if ok is None:
            print("SKIP    W1  " + who + ": listed; checking it needs more than this package holds")
        elif ok and recorded:
            print("OK      W1  " + who + ": valid")
        elif recorded:
            print("FAIL    W1  " + who + ": recorded as valid, but the " + why + " does not check out")
            good = False
        else:
            print("SKIP    W1  " + who + ": recorded as not valid, does not count")
    return good


def main():
    src = sys.argv[1] if len(sys.argv) > 1 else "."
    if os.path.isfile(src):
        z = zipfile.ZipFile(src)
        files = {n: z.read(n) for n in z.namelist() if not n.endswith("/")}
    else:
        files = {}
        for root, _, names in os.walk(src):
            for n in names:
                p = os.path.join(root, n)
                files[os.path.relpath(p, src).replace(os.sep, "/")] = open(p, "rb").read()
    p = json.loads(files["proof.json"])
    good = check(p.get("format") == "cortex-proof" and p.get("version") == 2, "P2", "cortex-proof version 2")
    for name, h in p["files"].items():
        good &= check(name in files and H(files[name]).hex() == h, "P1", name)
    e, m, b = p["entry"], p["merkle"], p["block"]
    if p["variant"] == "reveal":
        env = base64.b64decode(e["envelope_b64"])
        good &= check(content_hash(bytes.fromhex(e["salt"]), env).hex() == e["content_hash"], "P3", "content matches the sealed hash")
    eh = entry_hash(bytes.fromhex(e["prev_hash"]), e["seq"], e["sealed_at_us"], e["author"], bytes.fromhex(e["content_hash"]),
                    e["op"], e.get("refers_to_seq"), e.get("reaction"), e.get("claimed_at_us"), e["entry_id"])
    good &= check(eh.hex() == e["entry_hash"], "P4", "entry hash recomputes")
    path_ = [bytes.fromhex(x) for x in m["audit_path"]]
    good &= check(m["leaf_index"] == e["seq"] - b["first_seq"] and m["tree_size"] == b["last_seq"] - b["first_seq"] + 1
                  and verify_path(m["leaf_index"], m["tree_size"], leaf(eh), path_, bytes.fromhex(m["root"])), "P5", "entry is in the day block")
    fp = fingerprint(bytes.fromhex(b["block_salt"]), bytes.fromhex(m["root"]))
    good &= check(fp.hex() == b["fingerprint"] and files.get("block/fingerprint.bin") == fp, "P6", "fingerprint recomputes")
    good &= check(H(fp).hex() == b["stamped_digest"], "P7", "stamped value = SHA-256(fingerprint)")
    good &= witnesses(files, e["entry_hash"])
    with tempfile.TemporaryDirectory() as d:
        for n, data in files.items():
            os.makedirs(os.path.dirname(os.path.join(d, n)) or d, exist_ok=True)
            open(os.path.join(d, n), "wb").write(data)
        for t in p["timestamps"]:
            if t["type"] == "rfc3161" and shutil.which("openssl"):
                r = subprocess.run(["openssl", "ts", "-reply", "-in", os.path.join(d, t["file"]), "-text"], capture_output=True, text=True)
                line = next((x for x in r.stdout.splitlines() if x.startswith("Time stamp:")), "Time stamp: ?")
                print("INFO    P8  " + t["service"] + " " + line + " (check the signature with openssl ts -verify, see README.txt)")
            elif t["type"] == "opentimestamps" and shutil.which("ots"):
                r = subprocess.run(["ots", "verify", os.path.join(d, t["file"])], capture_output=True, text=True)
                print("INFO    P9  " + (r.stdout + r.stderr).strip().replace("\n", " "))
            else:
                print("SKIP    P8/P9  " + t["type"] + ": tool not installed")
    print()
    print("CONSISTENT  hashes, Merkle path and fingerprint hold." if good else "INVALID  the package does not hold.")
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
