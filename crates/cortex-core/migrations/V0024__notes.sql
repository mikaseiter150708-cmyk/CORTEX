-- Notes written by the system (05 §12).
-- What a version changed and which entries the change came from: the `ops` and `from_records` of
-- 05 §12.8 `note_revisions`, kept on `note_versions` (D-004 merged the two tables).
ALTER TABLE note_versions ADD COLUMN ops_json TEXT NULL CHECK (ops_json IS NULL OR json_valid(ops_json));
ALTER TABLE note_versions ADD COLUMN from_records_json TEXT NULL CHECK (from_records_json IS NULL OR json_valid(from_records_json));
-- The status line of a generated note ("Project · active · 2 December 2025 to 30 November 2026").
ALTER TABLE notes ADD COLUMN status_line TEXT NULL;
-- One generated note per target (entity, project, space).
CREATE UNIQUE INDEX idx_notes_target ON notes(target_type, target_id)
  WHERE target_type IS NOT NULL AND origin = 'generated';
-- When a run last brought the note up to date (with a new version, with nothing to change, or with a
-- proposal for a note that belongs to a person): "new since then" is measured from here (05 §12.8).
ALTER TABLE notes ADD COLUMN built_at INTEGER NULL;
