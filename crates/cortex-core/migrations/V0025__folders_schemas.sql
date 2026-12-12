-- 05 §17: what the folders and tagging-schema steps keep next to the tables of 03 (`folders`,
-- `folder_membership`, `schemas`, `schema_labels`, `tags`, `taggings`). Nothing here is part of the
-- seal; both tables can be rebuilt from the record and the runs.

-- The centroid of a folder (§17.2): the mean of the unit vectors of its primary members, per basis.
-- A basis is one embedding generation (`set:<embedding_sets.id>`) or, while no vectors exist, the
-- keyword-and-project vectors of the No-AI fallback (`lexical.v1`). A row is dropped whenever a person
-- changes the folder's members (move, merge, undo); the next run computes it again.
CREATE TABLE folder_centroids (
  folder_id  TEXT    NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  basis      TEXT    NOT NULL,
  n          INTEGER NOT NULL CHECK (n >= 0),                    -- members in the mean
  mean_f32   BLOB    NOT NULL CHECK (length(mean_f32) % 4 = 0),  -- dim × 4 bytes, little endian, not normalised
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (folder_id, basis)
) STRICT, WITHOUT ROWID;

-- What one run of a tagging schema said about one object (05 §17.5; the `tags(run_id, …)` table of 05).
-- `taggings` holds the current state after the reconciliation of §1.4 and cannot say "none" or keep
-- two runs side by side; coverage ("82 % tagged · 1,204 none · 96 low confidence") and `compare_runs`
-- read these rows. `labels` is the list of label keys, `[]` for "none".
CREATE TABLE schema_run_items (
  run_id      TEXT    NOT NULL REFERENCES derivation_runs(id) ON DELETE CASCADE,
  schema_id   TEXT    NOT NULL REFERENCES schemas(id) ON DELETE CASCADE,
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  labels      TEXT    NOT NULL CHECK (json_valid(labels)),
  confidence  REAL    NULL CHECK (confidence BETWEEN 0 AND 1),
  decided_by  TEXT    NOT NULL CHECK (decided_by IN ('rules','ai')),
  created_at  INTEGER NOT NULL,
  PRIMARY KEY (run_id, object_type, object_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_sri_schema_obj ON schema_run_items(schema_id, object_type, object_id);

CREATE TRIGGER records_ad_schema_run_items AFTER DELETE ON records
BEGIN
  DELETE FROM schema_run_items WHERE object_type = 'record' AND object_id = OLD.id;
END;
