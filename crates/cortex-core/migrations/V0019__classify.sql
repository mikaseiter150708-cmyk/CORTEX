-- Step 5.1 "Classify" (05 §4): two small bookkeeping tables of the derived layer. Nothing here is part
-- of the seal; both can be rebuilt from `records`, `record_annotations` and `chunk_vectors`.

-- The centroid of a space for the kNN of 05 §4.2: the running mean of the unit vectors of all records
-- with `space_id = space` and `space_conf >= 0.8`, per embedding generation. Updated after every batch
-- of the classify step, rebuilt in full by the consolidation ("sleep", 05 §15 S12).
CREATE TABLE space_centroids (
  space_id   TEXT    NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
  set_id     INTEGER NOT NULL REFERENCES embedding_sets(id) ON DELETE CASCADE,
  n          INTEGER NOT NULL CHECK (n >= 0),                 -- confident records in the mean
  mean_f32   BLOB    NOT NULL CHECK (length(mean_f32) % 4 = 0), -- dim × 4 bytes, little endian, not normalised
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (space_id, set_id)
) STRICT, WITHOUT ROWID;

-- Records the rules could not decide (kind_conf < 0.8 or space_conf < 0.75) and that a language model
-- has not seen yet. Filled by the rules pass in every mode; the model pass of the API and local modes
-- works it off. Its row count is the "units" of the classify line of the cost estimate (05 §2.8).
--   pending: waits for a model (No AI mode, budget, provider not reachable)
--   held:    the send gate keeps it on this Mac for the current provider (space access, sealed, secret)
--   failed:  the retry ladder of 05 §3.4 ended; the record keeps its No-AI result
CREATE TABLE classify_queue (
  record_id  TEXT    PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE,
  state      TEXT    NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','held','failed')),
  reason     TEXT    NULL,
  updated_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_classify_queue_state ON classify_queue(state);
