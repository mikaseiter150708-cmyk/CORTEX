-- spec/17 A and B (phase 6, p6-b): the activity sources of this phase as source kinds, the gaps a
-- paused source leaves, the reference times the clock is compared with, and the archived DKIM keys.
-- 03 conventions: STRICT, times as INTEGER UTC ms, ledger references by seq.

INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('git',      'git',      1, 'Git',      1),
  ('email',    'email',    1, 'E-mail',   1),
  ('calendar', 'calendar', 1, 'Calendar', 1);

-- a paused activity source (17 A: "Pause als gap"): opened by the `gap` ledger entry, closed when
-- the source is switched on again
CREATE TABLE activity_gaps (
  id          INTEGER PRIMARY KEY,
  source_kind TEXT    NOT NULL REFERENCES activity_sources_policy(source_kind),
  started_at  INTEGER NOT NULL,
  ended_at    INTEGER NULL,
  start_seq   INTEGER NOT NULL,
  end_seq     INTEGER NULL,
  CHECK (ended_at IS NULL OR ended_at >= started_at)
) STRICT;
CREATE INDEX idx_activity_gaps_open ON activity_gaps(source_kind) WHERE ended_at IS NULL;

-- 17 B2: a reference time next to the Mac's clock (a time-stamp service's genTime, a network time
-- answer); a difference above two minutes becomes a warning in the ledger once
CREATE TABLE clock_checks (
  id           INTEGER PRIMARY KEY,
  local_ms     INTEGER NOT NULL,
  reference_ms INTEGER NOT NULL,
  source       TEXT    NOT NULL,                 -- 'rfc3161:freetsa.org', 'ntp:time.apple.com'
  warned_seq   INTEGER NULL                      -- the ledger warning written for it
) STRICT;

-- 17 B1: DKIM public keys as fetched at import time ("Schlüssel beim Import sichern und mitstempeln")
CREATE TABLE dkim_keys (
  domain     TEXT    NOT NULL,
  selector   TEXT    NOT NULL,
  txt        TEXT    NOT NULL,                   -- the DNS TXT record: 'v=DKIM1; k=rsa; p=…'
  fetched_at INTEGER NOT NULL,
  ledger_seq INTEGER NULL,                       -- sealed with the record
  PRIMARY KEY (domain, selector, fetched_at)
) STRICT, WITHOUT ROWID;

-- 17 B2: the nightly check for one text with two dates looks records up by their text fingerprint
CREATE INDEX idx_rec_text_fp ON records(text_fp);
