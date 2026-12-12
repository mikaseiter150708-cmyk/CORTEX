CORTEX proof of first
=====================

This package shows that one entry of a personal record existed no later than the time given by
an independent public time stamp. It works without CORTEX.

Files
  proof.json                   the entry, its place in the day block, the block fingerprint
  block/fingerprint.bin        32 bytes: the value that was stamped is SHA-256 of this file
  block/tsa-*.tsr              RFC 3161 time-stamp responses (if any)
  block/tsa-*-chain.pem        certificates of the time-stamp authority
  block/fingerprint.bin.ots    OpenTimestamps proof, anchored in Bitcoin (if any)
  block/bitcoin-*.hdr          the 80-byte Bitcoin block header (if confirmed)
  witnesses/witnesses.json     other witnesses of this entry (if any): a trusted person's signature,
                               a signed mail, a signed commit; each with what it was checked against
  witnesses/*.eml              the exact bytes of a signed mail, with its DKIM key in witnesses.json
  certificate.pdf              a one-page summary; the proof is the files, not the page
  verify.py                    a small checker in plain Python 3

Check it
  1. cortex-verify cortex-proof-*.zip            (the full check, exit code 0 = valid)
  2. python3 verify.py cortex-proof-*.zip        (hashes, Merkle path, fingerprint, and the
                                                  person signatures and mail signatures in witnesses/)
  3. shasum -a 256 block/fingerprint.bin         equals "stamped_digest" in proof.json
  4. openssl ts -verify -data block/fingerprint.bin -in block/tsa-<service>.tsr \
       -CAfile <root certificate of the service> -untrusted block/tsa-<service>-chain.pem
  5. ots verify block/fingerprint.bin.ots        (needs the OpenTimestamps client)

What it reveals about other entries: only how many entries were sealed that day ("tree_size"),
this entry's position, and salted sibling hashes that say nothing about their content.

What it proves: existence no later than the earliest confirmed stamp. It does not prove a date
the source claimed ("claimed_at"), authorship towards others, or exclusivity.
