-- spec/19 Schema-Ergänzungen (Range: fields per entry, bridges between fields, transfers), adapted to 03
-- conventions: STRICT, times as INTEGER UTC ms, foreign keys to records and derivation runs.
-- `bridges` already exists (03 / 05 §14: a connection between two distant thoughts, a_* and c_*); spec 19
-- says to extend it, not to create it twice: a field bridge is a row whose two ends are evidence from two
-- fields, plus the object that connects them, the fields it touches, its strength and its first date.
CREATE TABLE fields (
  id        INTEGER PRIMARY KEY,
  name      TEXT    NOT NULL UNIQUE,
  parent_id INTEGER NULL REFERENCES fields(id) ON DELETE SET NULL,
  custom    INTEGER NOT NULL DEFAULT 0 CHECK (custom IN (0,1))     -- 1: added by the person
) STRICT;

CREATE TABLE record_fields (
  record_id TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  field_id  INTEGER NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
  weight    REAL    NOT NULL CHECK (weight > 0 AND weight <= 1),   -- an entry has 1–3 fields with weights
  run_id    TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  PRIMARY KEY (record_id, field_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX record_fields_field ON record_fields(field_id);

ALTER TABLE bridges ADD COLUMN object_type TEXT NULL
  CHECK (object_type IS NULL OR object_type IN ('note','direction','conversation'));
ALTER TABLE bridges ADD COLUMN object_id   TEXT NULL;
ALTER TABLE bridges ADD COLUMN fields_json TEXT NULL CHECK (fields_json IS NULL OR json_valid(fields_json));
ALTER TABLE bridges ADD COLUMN strength    REAL NULL;
ALTER TABLE bridges ADD COLUMN first_at    INTEGER NULL;
CREATE INDEX idx_bridges_object ON bridges(object_type, object_id) WHERE object_id IS NOT NULL;

CREATE TABLE transfers (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'trf_*' AND length(id) = 30),
  from_field INTEGER NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
  to_field   INTEGER NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
  from_seq   INTEGER NOT NULL,                                     -- ledger sequence of the earlier entry
  to_seq     INTEGER NOT NULL,                                     -- ledger sequence of the later entry
  similarity REAL    NOT NULL CHECK (similarity > 0 AND similarity <= 1),
  gap_days   INTEGER NOT NULL CHECK (gap_days >= 0),
  created_at INTEGER NOT NULL,
  CHECK (from_field <> to_field),
  UNIQUE (from_seq, to_seq)
) STRICT;
CREATE INDEX idx_transfers_fields ON transfers(from_field, to_field);
