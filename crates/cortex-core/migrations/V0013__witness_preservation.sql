-- spec/17 Schema-Ergänzungen (witnesses, corroboration, witness people, preservation copies, fixity
-- runs, activity source policy, hash_alg), adapted to 03 conventions (D-030): STRICT, prefixed ULID ids,
-- times as INTEGER UTC ms, JSON checked, booleans 0/1, ledger references by seq.
-- hash_alg is part of what was sealed: it is fixed at insert like every sealed column, so two guards keep
-- it from changing later (the forget and write-once guards of V0001 list their columns explicitly).

CREATE TABLE witnesses (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'wit_*' AND length(id) = 30),
  ledger_seq   INTEGER NOT NULL REFERENCES ledger_entries(seq) ON DELETE RESTRICT,
  kind         TEXT    NOT NULL CHECK (kind IN ('public_timestamp','dkim','git_signature','git_push','provider_export',
                                                'second_device','person_signature','publication','calendar')),
  evidence_ref TEXT    NOT NULL,                     -- file in the archive, header, signature
  verified_at  INTEGER NULL,
  valid        INTEGER NULL CHECK (valid IN (0,1)),
  details_json TEXT    NULL CHECK (details_json IS NULL OR json_valid(details_json))
) STRICT;
CREATE INDEX idx_witnesses_seq ON witnesses(ledger_seq);

CREATE TABLE corroboration (
  ledger_seq  INTEGER PRIMARY KEY REFERENCES ledger_entries(seq) ON DELETE RESTRICT,
  score       INTEGER NOT NULL CHECK (score BETWEEN 0 AND 5),
  computed_at INTEGER NOT NULL
) STRICT;

CREATE TABLE witness_people (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'wpp_*' AND length(id) = 30),
  display_name TEXT    NOT NULL,
  public_key   TEXT    NOT NULL UNIQUE,               -- Ed25519, hex
  verified_via TEXT    NOT NULL,                     -- qr_meeting, channel …
  added_at     INTEGER NOT NULL
) STRICT;

CREATE TABLE preservation_copies (
  id                TEXT    PRIMARY KEY CHECK (id GLOB 'pcp_*' AND length(id) = 30),
  kind              TEXT    NOT NULL CHECK (kind IN ('local','external_drive','icloud','nas','s3','steward','institution')),
  label             TEXT    NOT NULL,
  location_hint     TEXT    NULL,
  last_full_copy_at INTEGER NULL,
  last_fixity_at    INTEGER NULL,
  fixity_ok         INTEGER NULL CHECK (fixity_ok IN (0,1)),
  media_born_at     INTEGER NULL                     -- for the five-year media-age warning
) STRICT;

CREATE TABLE fixity_runs (
  id            TEXT    PRIMARY KEY CHECK (id GLOB 'fxr_*' AND length(id) = 30),
  copy_id       TEXT    NOT NULL REFERENCES preservation_copies(id) ON DELETE CASCADE,
  started_at    INTEGER NOT NULL,
  finished_at   INTEGER NULL,
  files_checked INTEGER NULL CHECK (files_checked IS NULL OR files_checked >= 0),
  files_bad     INTEGER NULL CHECK (files_bad IS NULL OR files_bad >= 0),
  repaired      INTEGER NULL CHECK (repaired IS NULL OR repaired >= 0),
  CHECK (finished_at IS NULL OR finished_at >= started_at)
) STRICT;
CREATE INDEX idx_fixity_runs_copy ON fixity_runs(copy_id, started_at);

CREATE TABLE activity_sources_policy (
  source_kind    TEXT    PRIMARY KEY,                -- email, calendar, git, doc_versions, shell, browser, media
  enabled        INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)),   -- every source is off by default
  keep_raw       INTEGER NOT NULL DEFAULT 0 CHECK (keep_raw IN (0,1)),
  retention_days INTEGER NULL CHECK (retention_days IS NULL OR retention_days > 0)  -- NULL = forever
) STRICT;
INSERT INTO activity_sources_policy(source_kind) VALUES
  ('email'),('calendar'),('git'),('doc_versions'),('shell'),('browser'),('media');

-- algorithm agility of the ledger (17 C4)
ALTER TABLE ledger_entries ADD COLUMN hash_alg TEXT NOT NULL DEFAULT 'sha256' CHECK (hash_alg GLOB '[a-z0-9-]*');
ALTER TABLE blocks         ADD COLUMN hash_alg TEXT NOT NULL DEFAULT 'sha256' CHECK (hash_alg GLOB '[a-z0-9-]*');

CREATE TRIGGER ledger_bu_hash_alg BEFORE UPDATE OF hash_alg ON ledger_entries
WHEN NEW.hash_alg IS NOT OLD.hash_alg
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: hash_alg is sealed'); END;

CREATE TRIGGER blocks_bu_hash_alg BEFORE UPDATE OF hash_alg ON blocks
WHEN NEW.hash_alg IS NOT OLD.hash_alg
BEGIN SELECT RAISE(ABORT, 'CORTEX_BLOCK_IMMUTABLE: hash_alg is sealed'); END;
