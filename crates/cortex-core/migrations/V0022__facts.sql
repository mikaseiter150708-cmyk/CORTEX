-- 05 §5–§7: what the entities-and-facts step keeps next to the tables of 03 (`entities`,
-- `entity_aliases`, `entity_mentions`, `entity_merges`, `entity_merge_moves`, `facts`, `provenance`).

-- Entity types of 05 §5.2 that 03 does not seed. `organization` of 05 is `company` of 03; the one
-- entity `user` is a `person` row with `is_self = 1`.
INSERT OR IGNORE INTO entity_types(key, label, plural, icon, builtin, extension_table, created_by, created_at) VALUES
  ('product', 'Product', 'Products', 'product', 1, NULL, 'system', 0),
  ('event',   'Event',   'Events',   'event',   1, NULL, 'system', 0);

-- Which conversations job `extract_conv` has read, and up to which record: a conversation is read
-- again when it has grown.
CREATE TABLE extract_scans (
  conversation_id TEXT    PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
  last_record_num INTEGER NOT NULL,
  scanned_at      INTEGER NOT NULL,
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL
) STRICT, WITHOUT ROWID;

-- An entity as one reading of one conversation named it. Job `extract_conv` writes the row, job
-- `resolve_entities` decides which entity it is (§6) and notes it in `entity_id`.
CREATE TABLE entity_candidates (
  id              TEXT    PRIMARY KEY CHECK (id GLOB 'ecd_*' AND length(id) = 30),
  conversation_id TEXT    NULL REFERENCES conversations(id) ON DELETE CASCADE,
  name            TEXT    NOT NULL,
  type            TEXT    NOT NULL REFERENCES entity_types(key),
  known_id        TEXT    NULL REFERENCES entities(id) ON DELETE SET NULL,   -- gazetteer hit / known_id of the answer
  aliases         TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(aliases)),
  description     TEXT    NULL,
  evidence_json   TEXT    NOT NULL CHECK (json_valid(evidence_json)),        -- [{"record_id","quote_start","quote_end"}]
  mentions        INTEGER NOT NULL DEFAULT 1,
  extracted_by    TEXT    NOT NULL CHECK (extracted_by IN ('rule','llm')),
  status          TEXT    NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending','known','created','merged','asked','dropped')),
  entity_id       TEXT    NULL REFERENCES entities(id) ON DELETE SET NULL,   -- where it ended up
  score           REAL    NULL,                                              -- §6.1 score of the best candidate
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,   -- extract run
  resolve_run_id  TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,   -- resolve run
  created_at      INTEGER NOT NULL,
  decided_at      INTEGER NULL,
  CHECK ((status = 'pending') = (decided_at IS NULL))
) STRICT;
CREATE INDEX idx_ecd_pending ON entity_candidates(created_at) WHERE status = 'pending';
CREATE INDEX idx_ecd_conv    ON entity_candidates(conversation_id);

-- A fact as one reading named it. `subject_ref` / `object_ref` point at an entity (`ent_…`) or at a
-- candidate of the same reading (`ecd_…`); job `reconcile_facts` turns the row into a fact (§7) once
-- its candidates are resolved.
CREATE TABLE fact_candidates (
  id                   TEXT    PRIMARY KEY CHECK (id GLOB 'fcd_*' AND length(id) = 30),
  conversation_id      TEXT    NULL REFERENCES conversations(id) ON DELETE CASCADE,
  subject_ref          TEXT    NOT NULL,
  predicate            TEXT    NOT NULL,
  object_text          TEXT    NOT NULL,
  object_ref           TEXT    NULL,
  negated              INTEGER NOT NULL DEFAULT 0 CHECK (negated IN (0,1)),
  valid_from           INTEGER NULL,
  valid_from_precision TEXT    NOT NULL DEFAULT 'unknown' CHECK (valid_from_precision IN ('day','month','year','unknown')),
  valid_to             INTEGER NULL,
  temporal_cue         TEXT    NOT NULL DEFAULT 'none'
                       CHECK (temporal_cue IN ('none','now','since','until','switched','no_longer','planned')),
  confidence           REAL    NOT NULL CHECK (confidence BETWEEN 0 AND 1),
  asserted_by          TEXT    NOT NULL CHECK (asserted_by IN ('user','assistant','tool','quoted')),   -- 05 §5.3
  evidence_json        TEXT    NOT NULL CHECK (json_valid(evidence_json)),
  recorded_at          INTEGER NOT NULL,              -- sealed_at of the youngest evidence record (§5.6)
  evidence_num         INTEGER NOT NULL,              -- records.num of that record: order inside one import
  extracted_by         TEXT    NOT NULL CHECK (extracted_by IN ('rule','llm')),
  status               TEXT    NOT NULL DEFAULT 'pending'
                       CHECK (status IN ('pending','created','duplicate','dropped')),
  outcome              TEXT    NULL,                  -- 'new','refinement','supersedes','history','disputed','retracted', a drop reason
  fact_id              TEXT    NULL REFERENCES facts(id) ON DELETE SET NULL,
  run_id               TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  reconcile_run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at           INTEGER NOT NULL,
  decided_at           INTEGER NULL,
  CHECK ((status = 'pending') = (decided_at IS NULL))
) STRICT;
CREATE INDEX idx_fcd_pending ON fact_candidates(created_at) WHERE status = 'pending';
CREATE INDEX idx_fcd_conv    ON fact_candidates(conversation_id);

-- The machine's note of 05 §6.3: a model said "different" about two entities. Not binding for the
-- person; it only keeps the same question from being asked again for 90 days.
CREATE TABLE entity_pair_marks (
  a_id       TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  b_id       TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  kind       TEXT    NOT NULL CHECK (kind IN ('er_distinct')),
  confidence REAL    NULL,
  reason     TEXT    NULL,
  run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (a_id, b_id, kind),
  CHECK (a_id < b_id)
) STRICT, WITHOUT ROWID;
