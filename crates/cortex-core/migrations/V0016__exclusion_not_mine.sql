-- Exclusion rules and "Not mine" (04 §10–§11): which rule hid or AI-excluded which stored record, and
-- the marks of conversations, records, sources and projects that are not the person's own. Both are
-- bookkeeping of the derived layer: the sealed text and the ledger entries of the records never change.

CREATE TABLE exclusion_matches (
  rule_id   TEXT    NOT NULL REFERENCES exclusion_rules(id) ON DELETE CASCADE,
  record_id TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  effect    TEXT    NOT NULL CHECK (effect IN ('hide','seal_only')),
  at        INTEGER NOT NULL,
  PRIMARY KEY (rule_id, record_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_excl_match_record ON exclusion_matches(record_id);

CREATE TABLE not_mine_marks (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'nmm_*' AND length(id) = 30),
  scope      TEXT    NOT NULL CHECK (scope IN ('conversation','record','source','project')),
  scope_id   TEXT    NOT NULL,                      -- conv_… / rec_… / src_… / prj_…
  records    INTEGER NOT NULL DEFAULT 0,            -- records hidden by the mark
  effects    TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(effects)),  -- derived objects touched, for undo
  ledger_seq INTEGER NULL,                          -- system entry `not_mine`
  marked_at  INTEGER NOT NULL,
  undone_at  INTEGER NULL,
  undo_seq   INTEGER NULL,                          -- system entry `not_mine_undone`
  created_by TEXT    NOT NULL,
  CHECK ((undone_at IS NULL) OR undone_at >= marked_at)
) STRICT;
CREATE UNIQUE INDEX idx_nmm_active ON not_mine_marks(scope, scope_id) WHERE undone_at IS NULL;
CREATE INDEX idx_nmm_scope ON not_mine_marks(scope_id, marked_at);
