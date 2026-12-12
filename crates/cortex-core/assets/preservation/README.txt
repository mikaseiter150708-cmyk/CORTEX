CORTEX Preservation Package
===========================

(Deutsch weiter unten.)

This folder is a complete, readable copy of a personal record kept with CORTEX: what was said
and written, the notes made from it, and the sealed ledger that shows when each entry existed.
It needs no CORTEX, no macOS and no special software. Everything is plain text (UTF-8), JSON Lines
(one JSON object per line), Markdown, or a small binary file whose format is described here.

What is where
  bagit.txt, bag-info.txt          this is a "BagIt" package (RFC 8493), a library standard
  manifest-sha256.txt              the SHA-256 of every file under data/
  tagmanifest-sha256.txt           the SHA-256 of the files at the top
  data/records/records.jsonl       every record, one per line (FIELDS.txt explains each field)
  data/records/conversations.jsonl the conversations; sources.jsonl where things came from
  data/notes/*.md                  the notes, Markdown with a short header
  data/media/                      the list of files that came in (README.txt there)
  data/ledger/entries.jsonl        every ledger entry with its sealed content (the "chain")
  data/ledger/blocks.jsonl         one sealed block per day: Merkle root, salt, fingerprint
  data/ledger/timestamps/          public time stamps: RFC 3161 (.tsr) and OpenTimestamps (.ots)
  data/witnesses/witnesses.jsonl   further witnesses (signed e-mail, signed commits, ...)
  data/verify/verify_archive.py    a checker in plain Python 3 (no packages needed)
  data/verify/cortex-verify/       the source of the full checker, in Rust
  data/sqlite/cortex.sqlite        (only if chosen) the database as plain SQLite 3

Check it
  1. python3 data/verify/verify_archive.py
     Recomputes every hash below and prints OK or FAIL per check; exit code 0 means valid.
  2. Without any program: shasum -a 256 <file> and compare with manifest-sha256.txt.
  3. Public time stamps: for a day D with fingerprint F (64 hex characters in blocks.jsonl), write
     the 32 bytes of F into a file fp.bin, then
       openssl ts -verify -data fp.bin -in data/ledger/timestamps/<D>-<id>.tsr -CAfile <root of the TSA>
       ots verify -f fp.bin data/ledger/timestamps/<D>-<id>.ots      (OpenTimestamps client)
     The value a service stamped is SHA-256(F).

How the hashes are made (spec "ledger v2"; all numbers big-endian, H = SHA-256)
  content_hash = H("cortex:content:v2" 0x00 || salt || envelope)
  envelope     = "CXE2" then fields sorted by tag: tag (1 byte) || length (4 bytes) || value.
                 Tag 1 type, 2 text, 3 speaker, 4 kind, 5 source kind, 6 client, 7 title,
                 8 file SHA-256, 9 reason, 10 target entry, 11 result, 12 authorship spans.
  entry_hash   = H("cortex:entry:v2" 0x00 || prev_hash || seq (8 bytes) || sealed_at_us (8 bytes)
                   || len+author || content_hash || len+op || opt(refers_to_seq)
                   || opt(len+reaction) || opt(claimed_at_us) || len+entry_id)
                 where len+x is a 4-byte length followed by x, and opt(x) is 0x00 when absent or
                 0x01 followed by x. The first entry's prev_hash is 32 zero bytes.
  day block    = Merkle tree of RFC 9162 over the entry hashes of the day, in order:
                 leaf = H(0x00 || entry_hash), node = H(0x01 || left || right)
  fingerprint  = H("cortex:fingerprint:v2" 0x00 || block_salt || merkle_root)
  stamped      = H(fingerprint)
  Each entry's hash includes the one before it, so no entry can be changed, removed or put in
  between without every later hash changing; each day's fingerprint was stamped by public services.
  The field hash_alg names the hash ("sha256"); a later, stronger hash would be added beside it.

What it proves, and what not
  That an entry existed no later than the earliest confirmed time stamp of its day. It does not
  prove a date that a source claimed (claimed_at), nor who wrote something towards others.
  An entry that was "forgotten" keeps its place and hashes in the chain, but its content and salt
  are gone; the chain still checks.

----------------------------------------------------------------------------------------------------

CORTEX Bewahrungspaket
======================

Dieser Ordner ist eine vollständige, lesbare Kopie einer persönlichen Akte aus CORTEX: was gesagt
und geschrieben wurde, die Notizen daraus und das versiegelte Ledger, das zeigt, wann jeder Eintrag
existierte. Er braucht weder CORTEX noch macOS noch besondere Software. Alles ist reiner Text
(UTF-8), JSON Lines (ein JSON-Objekt pro Zeile), Markdown oder eine kleine Binärdatei, deren Format
oben beschrieben ist.

Was wo liegt
  bagit.txt, bag-info.txt          ein "BagIt"-Paket (RFC 8493), ein Bibliotheksstandard
  manifest-sha256.txt              SHA-256 jeder Datei unter data/
  data/records/records.jsonl       jeder Eintrag, eine Zeile pro Eintrag (Felder: FIELDS.txt)
  data/notes/*.md                  die Notizen als Markdown
  data/ledger/                     Kette, Tagesblöcke und öffentliche Zeitstempel
  data/verify/verify_archive.py    Prüfprogramm in reinem Python 3 (keine Pakete nötig)
  data/verify/cortex-verify/       Quelltext des vollständigen Prüfers in Rust

Prüfen
  1. python3 data/verify/verify_archive.py
     Rechnet alle Hashes nach und meldet je Prüfung OK oder FAIL; Exit-Code 0 heisst gültig.
  2. Ohne Programm: shasum -a 256 <Datei> und mit manifest-sha256.txt vergleichen.
  3. Zeitstempel: Fingerprint F eines Tages (64 Hex-Zeichen in blocks.jsonl) als 32 Bytes in
     fp.bin schreiben, dann "openssl ts -verify -data fp.bin -in <D>-<id>.tsr -CAfile <Wurzel>"
     bzw. "ots verify -f fp.bin <D>-<id>.ots". Gestempelt wurde SHA-256(F).

Die Hash-Verfahren stehen oben ("How the hashes are made"). Jeder Eintrags-Hash enthält den
vorherigen; jeder Tages-Fingerprint wurde öffentlich gestempelt. Bewiesen wird, dass ein Eintrag
spätestens zur Zeit des frühesten bestätigten Stempels seines Tages existierte – nicht ein von
einer Quelle behauptetes Datum (claimed_at) und nicht die Urheberschaft gegenüber Dritten.
