-- Check date for hypotheses (spec 24 §3, D-076). Four derived columns on `directions`, parsed only
-- from the sealed text of the person's commitment record (`Prediction:` / `Holds if:` / `Check by:` /
-- `Probability:`), never set by hand or by an AI. SQLite adds no table CHECK with ALTER TABLE, so
-- "only on a hypothesis" and "resolve_by and criterion only with commit_seq" are checked in code
-- (`directions::predict`). Nothing of the sealed format changes.
ALTER TABLE directions ADD COLUMN commit_seq  INTEGER NULL;
ALTER TABLE directions ADD COLUMN resolve_by  TEXT    NULL;
ALTER TABLE directions ADD COLUMN criterion   TEXT    NULL;
ALTER TABLE directions ADD COLUMN probability REAL    NULL CHECK (probability IS NULL OR probability BETWEEN 0.01 AND 0.99);
CREATE INDEX idx_dir_resolve_by ON directions(resolve_by) WHERE commit_seq IS NOT NULL;
-- The commitment's `source_kind = manual` (spec 24 §2, the kind of test vector TV-1): a record the
-- person writes by hand in a form, live, dedupe family `capture`.
INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('manual', 'capture', 1, 'Written by hand', 1);
