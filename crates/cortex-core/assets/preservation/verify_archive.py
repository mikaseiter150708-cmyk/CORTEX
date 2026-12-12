#!/usr/bin/env python3
"""Check a CORTEX Preservation Package without CORTEX. Python 3.8+, standard library only.

    python3 data/verify/verify_archive.py            (run in the package folder)
    python3 verify_archive.py <package folder or .zip>

It checks, in this order:
  B1  bagit.txt is BagIt 1.0
  B2  every file in manifest-sha256.txt has its SHA-256 (no file missing, none changed)
  B3  every tag file in tagmanifest-sha256.txt has its SHA-256
  L1  the ledger starts at entry 1 and has no gap
  L2  every entry links to the one before it (prev_hash)
  L3  every entry hash recomputes (spec 06 section 1.7)
  L4  every kept envelope hashes to its content hash (spec 06 section 1.6)
  K1  every sealed day block: the Merkle root over its entry hashes recomputes (RFC 9162)
  K2  every sealed day block: the fingerprint recomputes; the stamped value is SHA-256(fingerprint)
  T1  every public time stamp file names the stamped value of its day (RFC 3161 message imprint,
      OpenTimestamps file digest); the signature or Bitcoin proof itself is checked by
      `openssl ts -verify` and `ots verify` when they are installed (see README.txt)
  R1  every record's text equals the text sealed in its ledger entry
Exit code 0 = all checks held, 1 = at least one failed.
"""
import base64, hashlib, json, os, shutil, struct, subprocess, sys, tempfile, zipfile

H = lambda b: hashlib.sha256(b).digest()
T_CONTENT = b"cortex:content:v2\x00"
T_ENTRY = b"cortex:entry:v2\x00"
T_FP = b"cortex:fingerprint:v2\x00"


def lp(s):
    b = s.encode() if isinstance(s, str) else s
    return struct.pack(">I", len(b)) + b


def opt_u64(v): return b"\x00" if v is None else b"\x01" + struct.pack(">Q", v)
def opt_i64(v): return b"\x00" if v is None else b"\x01" + struct.pack(">q", v)
def opt_str(v): return b"\x00" if v is None else b"\x01" + lp(v)


def content_hash(salt, env): return H(T_CONTENT + salt + env)


def entry_hash(prev, seq, sealed_us, author, ch, op, refers, reaction, claimed, entry_id):
    return H(T_ENTRY + prev + struct.pack(">Q", seq) + struct.pack(">q", sealed_us)
             + lp(author) + ch + lp(op) + opt_u64(refers) + opt_str(reaction)
             + opt_i64(claimed) + lp(entry_id))


def leaf(e): return H(b"\x00" + e)
def node(l, r): return H(b"\x01" + l + r)


def mth(D):                                 # RFC 9162 section 2.1.1, iterative-safe for big days
    leaves = [leaf(d) for d in D]

    def rec(lo, hi):
        n = hi - lo
        if n == 0: return H(b"")
        if n == 1: return leaves[lo]
        k = 1
        while k * 2 < n: k *= 2
        return node(rec(lo, lo + k), rec(lo + k, hi))
    return rec(0, len(leaves))


def fingerprint(block_salt, root): return H(T_FP + block_salt + root)


def envelope_fields(env):
    """CXE2 envelope -> {tag: bytes}; None if it is not a valid envelope (spec 06 section 1.4)."""
    if env[:4] != b"CXE2": return None
    out, i, last = {}, 4, -1
    while i < len(env):
        if i + 5 > len(env): return None
        tag = env[i]; (n,) = struct.unpack(">I", env[i + 1:i + 5]); i += 5
        if tag <= last or i + n > len(env): return None
        out[tag] = env[i:i + n]; i += n; last = tag
    return out


class Files:
    def __init__(self, src):
        self.zip = None
        if os.path.isfile(src):
            self.zip = zipfile.ZipFile(src)
            names = [n for n in self.zip.namelist() if not n.endswith("/")]
            tops = {n.split("/", 1)[0] for n in names}
            self.prefix = (tops.pop() + "/") if len(tops) == 1 and not any(n == "bagit.txt" for n in names) else ""
        else:
            self.root = src
            self.prefix = ""

    def read(self, rel):
        try:
            if self.zip: return self.zip.read(self.prefix + rel)
            with open(os.path.join(self.root, rel), "rb") as f: return f.read()
        except (KeyError, FileNotFoundError):
            return None

    def sha256(self, rel):
        h = hashlib.sha256()
        try:
            if self.zip:
                with self.zip.open(self.prefix + rel) as f:
                    for b in iter(lambda: f.read(1 << 20), b""): h.update(b)
            else:
                with open(os.path.join(self.root, rel), "rb") as f:
                    for b in iter(lambda: f.read(1 << 20), b""): h.update(b)
        except (KeyError, FileNotFoundError):
            return None
        return h.hexdigest()

    def lines(self, rel):
        data = self.read(rel)
        if data is None: return []
        return [json.loads(l) for l in data.decode("utf-8").splitlines() if l.strip()]


class Report:
    def __init__(self): self.good, self.counts = True, {}

    def fail(self, code, msg):
        self.good = False
        print("FAIL    " + code + "  " + msg)

    def ok(self, code, msg): print("OK      " + code + "  " + msg)


def default_src():
    here = os.path.dirname(os.path.abspath(__file__))
    root = os.path.dirname(os.path.dirname(here))      # data/verify -> package root
    return root if os.path.exists(os.path.join(root, "bagit.txt")) else "."


def main():
    src = sys.argv[1] if len(sys.argv) > 1 else default_src()
    f, r = Files(src), Report()

    # B: the bag
    bagit = f.read("bagit.txt") or b""
    if b"BagIt-Version: 1.0" in bagit: r.ok("B1", "BagIt 1.0")
    else: r.fail("B1", "bagit.txt missing or not BagIt 1.0")
    for code, manifest in (("B2", "manifest-sha256.txt"), ("B3", "tagmanifest-sha256.txt")):
        text = (f.read(manifest) or b"").decode("utf-8")
        n, bad = 0, 0
        for line in text.splitlines():
            if not line.strip(): continue
            digest, rel = line.split(None, 1)
            n += 1
            got = f.sha256(rel.strip())
            if got != digest:
                bad += 1
                r.fail(code, rel.strip() + (" is missing" if got is None else " changed"))
        if n == 0: r.fail(code, manifest + " is missing or empty")
        elif bad == 0: r.ok(code, "%d files hold their SHA-256 (%s)" % (n, manifest))

    # L: the chain
    entries = f.lines("data/ledger/entries.jsonl")
    by_seq, prev, bad = {}, b"\x00" * 32, {"L1": 0, "L2": 0, "L3": 0, "L4": 0}
    for i, e in enumerate(entries):
        if e["seq"] != i + 1:
            bad["L1"] += 1; r.fail("L1", "expected entry %d, found %d" % (i + 1, e["seq"]))
        ph, eh, ch = bytes.fromhex(e["prev_hash"]), bytes.fromhex(e["entry_hash"]), bytes.fromhex(e["content_hash"])
        if ph != prev:
            bad["L2"] += 1; r.fail("L2", "entry %d does not link to the one before" % e["seq"])
        calc = entry_hash(ph, e["seq"], e["sealed_at_us"], e["author"], ch, e["op"], e.get("refers_to_seq"),
                          e.get("reaction"), e.get("claimed_at_us"), e["entry_id"])
        if calc != eh:
            bad["L3"] += 1; r.fail("L3", "entry %d: entry hash does not recompute" % e["seq"])
        if e.get("salt") and e.get("envelope_b64"):
            env = base64.b64decode(e["envelope_b64"])
            if content_hash(bytes.fromhex(e["salt"]), env) != ch:
                bad["L4"] += 1; r.fail("L4", "entry %d: content does not match its sealed hash" % e["seq"])
            e["_env"] = env
        by_seq[e["seq"]] = e
        prev = eh
    if not entries: r.fail("L1", "data/ledger/entries.jsonl is missing or empty")
    else:
        kept = sum(1 for e in entries if "_env" in e)
        if bad["L1"] == 0: r.ok("L1", "%d entries, no gap" % len(entries))
        if bad["L2"] == 0: r.ok("L2", "every entry links to the one before")
        if bad["L3"] == 0: r.ok("L3", "every entry hash recomputes")
        if bad["L4"] == 0: r.ok("L4", "%d kept contents match their sealed hashes (%d forgotten)" % (kept, len(entries) - kept))

    # K: the day blocks
    digests, sealed, kbad = {}, 0, 0
    for b in f.lines("data/ledger/blocks.jsonl"):
        if b["status"] == "open" or b.get("last_seq") is None: continue
        sealed += 1
        leaves = []
        for s in range(b["first_seq"], b["last_seq"] + 1):
            e = by_seq.get(s)
            if e is None: break
            leaves.append(bytes.fromhex(e["entry_hash"]))
        if len(leaves) != b["last_seq"] - b["first_seq"] + 1:
            kbad += 1; r.fail("K1", b["day"] + ": entries of the block are missing"); continue
        root = mth(leaves)
        if root.hex() != b["merkle_root"]:
            kbad += 1; r.fail("K1", b["day"] + ": Merkle root does not recompute"); continue
        fp = fingerprint(bytes.fromhex(b["block_salt"]), root)
        if fp.hex() != b["fingerprint"]:
            kbad += 1; r.fail("K2", b["day"] + ": fingerprint does not recompute"); continue
        digests[b["day"]] = (fp, H(fp))
    if kbad == 0: r.ok("K1/K2", "%d sealed day blocks: Merkle roots and fingerprints recompute" % sealed)

    # T: the public time stamps
    tdir = None
    stamps = [t for t in f.lines("data/ledger/timestamps.jsonl") if t.get("file")]
    tbad, confirmed = 0, 0
    for t in stamps:
        tok = f.read("data/" + t["file"])
        d = digests.get(t["day"])
        if tok is None:
            tbad += 1; r.fail("T1", t["file"] + " is missing"); continue
        if d is None:
            tbad += 1; r.fail("T1", t["file"] + ": its day is not a checked sealed block"); continue
        if d[1] not in tok:
            tbad += 1; r.fail("T1", t["file"] + ": does not name the stamped value of " + t["day"]); continue
        if t.get("status") == "confirmed": confirmed += 1
        if tdir is None: tdir = tempfile.mkdtemp(prefix="cortex-verify-")
        p = os.path.join(tdir, os.path.basename(t["file"]))
        open(p, "wb").write(tok)
        if t["service"] == "rfc3161" and shutil.which("openssl"):
            out = subprocess.run(["openssl", "ts", "-reply", "-in", p, "-text"], capture_output=True, text=True).stdout
            line = next((x for x in out.splitlines() if x.startswith("Time stamp:")), "Time stamp: ?")
            print("INFO    T2  %s %s %s (signature: openssl ts -verify, see README.txt)" % (t["day"], t["provider"], line))
        elif t["service"] == "opentimestamps" and shutil.which("ots"):
            fpfile = p + ".fingerprint"; open(fpfile, "wb").write(d[0])
            res = subprocess.run(["ots", "verify", "-f", fpfile, p], capture_output=True, text=True)
            print("INFO    T2  %s %s" % (t["day"], (res.stdout + res.stderr).strip().replace("\n", " ")))
    if tdir: shutil.rmtree(tdir, ignore_errors=True)
    if tbad == 0: r.ok("T1", "%d time stamp files name their day's stamped value (%d confirmed)" % (len(stamps), confirmed))

    # R: records against what was sealed
    rbad, rn = 0, 0
    for rec in f.lines("data/records/records.jsonl"):
        s = rec.get("ledger_seq")
        if s is None: continue
        e = by_seq.get(s)
        env = e.get("_env") if e else None
        fields = envelope_fields(env) if env else None
        rn += 1
        if fields is None or fields.get(2, b"").decode("utf-8") != rec["text"]:
            rbad += 1; r.fail("R1", "%s differs from sealed entry %s" % (rec["id"], s))
    if rbad == 0: r.ok("R1", "%d records equal their sealed text" % rn)

    print()
    print("VALID  the package holds: files, chain, blocks and time stamp bindings." if r.good
          else "INVALID  at least one check failed (see FAIL lines).")
    return 0 if r.good else 1


if __name__ == "__main__":
    sys.exit(main())
