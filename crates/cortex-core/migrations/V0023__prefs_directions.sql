-- 05 §10, §11 and §13: what the steps 5.5 (preferences, decisions) and 5.9 (directions, dead ends,
-- outcomes) keep next to the tables of 03 (`preferences`, `decisions`, `directions`, `dead_ends`,
-- `outcomes`, `provenance`, `links`, `inbox_items`).

-- 05 §11.5: a preference is stored in English; the person's own words stay next to it.
ALTER TABLE preferences ADD COLUMN statement_src TEXT;

-- An outcome names the run that found it, how sure the run was, and the word of 05 §13.2 where 03
-- has no value for it (`partially`; `disproved` is stored as `refuted`).
ALTER TABLE outcomes ADD COLUMN run_id TEXT REFERENCES derivation_runs(id) ON DELETE SET NULL;
ALTER TABLE outcomes ADD COLUMN confidence REAL CHECK (confidence IS NULL OR confidence BETWEEN 0 AND 1);
ALTER TABLE outcomes ADD COLUMN detail TEXT;

-- 05 §2.2, No AI: a preference or decision found by the lexicon alone is a candidate in the Inbox,
-- never active by itself. It lives here until the person accepts it (then it becomes a row of
-- `preferences` / `decisions` with `created_by = 'user'`) or dismisses it (then it is never proposed
-- again: `text_key` finds the same words in a later conversation).
CREATE TABLE memory_candidates (
  id              TEXT    PRIMARY KEY CHECK (id GLOB 'mcd_*' AND length(id) = 30),
  kind            TEXT    NOT NULL CHECK (kind IN ('preference','decision')),
  conversation_id TEXT    NULL REFERENCES conversations(id) ON DELETE SET NULL,
  statement       TEXT    NOT NULL,                 -- the person's sentence, as written
  text_key        TEXT    NOT NULL,                 -- lower case, letters and digits only
  signal          TEXT    NOT NULL,                 -- lexicon entry ('bitte immer', 'wir nehmen') or 'yes_no'
  detail_json     TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json)),  -- {"base":0.9} / {"question":"…","answer":"no"}
  confidence      REAL    NOT NULL CHECK (confidence BETWEEN 0 AND 1),
  status          TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open','accepted','dismissed')),
  object_id       TEXT    NULL,                     -- pref_… / dec_… once accepted
  inbox_id        TEXT    NULL REFERENCES inbox_items(id) ON DELETE SET NULL,
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at      INTEGER NOT NULL,
  decided_at      INTEGER NULL,
  CHECK ((status = 'open') = (decided_at IS NULL))
) STRICT;
CREATE UNIQUE INDEX idx_mcd_key ON memory_candidates(kind, text_key);
CREATE INDEX idx_mcd_open ON memory_candidates(created_at) WHERE status = 'open';

-- Where the words of a candidate stand. A forgotten record takes its evidence with it.
CREATE TABLE memory_candidate_evidence (
  candidate_id TEXT    NOT NULL REFERENCES memory_candidates(id) ON DELETE CASCADE,
  record_id    TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  quote_start  INTEGER NOT NULL,                    -- character offsets in records.text
  quote_end    INTEGER NOT NULL CHECK (quote_end > quote_start),
  role         TEXT    NOT NULL DEFAULT 'statement' CHECK (role IN ('statement','question')),
  PRIMARY KEY (candidate_id, record_id, quote_start)
) STRICT, WITHOUT ROWID;

-- Which conversations a step has looked at, and up to which record: a conversation is looked at
-- again when it has grown. Steps: 'extract_prefs_decisions', 'extract_directions', 'detect_outcomes'.
CREATE TABLE memory_scans (
  step            TEXT    NOT NULL,
  conversation_id TEXT    NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  last_record_num INTEGER NOT NULL,
  scanned_at      INTEGER NOT NULL,
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  PRIMARY KEY (step, conversation_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_out_ledger ON outcomes(ledger_seq);
