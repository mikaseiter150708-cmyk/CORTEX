-- 05 §8–§9: what the lessons step keeps next to the tables of 03 (`lessons`, `lesson_signals`,
-- `correction_moments`, `lesson_events`, `provenance`).
--
-- A lesson candidate is ONE confirmation of a rule: what one correction moment said (or, later, an
-- MCP `correct` or an imported memory file). Job `detect_lessons` writes it, job `merge_lessons`
-- decides whether it becomes a new lesson or joins an existing one. The rows stay afterwards: the
-- confidence of 05 §9.3 is a noisy-OR over all confirmations of a lesson (c · src · rec), the
-- severity of §9.4 counts distinct moments, and a second run over the same moment (§1.4) has to know
-- what the first one said.
CREATE TABLE lesson_candidates (
  id              TEXT    PRIMARY KEY CHECK (id GLOB 'lcd_*' AND length(id) = 30),
  moment_id       TEXT    NULL REFERENCES correction_moments(id) ON DELETE CASCADE,
  conversation_id TEXT    NULL REFERENCES conversations(id) ON DELETE CASCADE,
  source          TEXT    NOT NULL CHECK (source IN ('moment','mcp_correct','memory_import')),
  extracted_by    TEXT    NOT NULL CHECK (extracted_by IN ('template','llm')),
  prompt_version  TEXT    NOT NULL,                 -- 'lesson_template.v1' | 'lesson_extract.v3'
  lesson_json     TEXT    NOT NULL CHECK (json_valid(lesson_json)),     -- the `lesson` object of lesson.v2
  evidence_json   TEXT    NOT NULL CHECK (json_valid(evidence_json)),   -- [{"record_id","role","quote_start","quote_end"}]
  signals         TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(signals)),  -- ["neg_short","reminder"]
  c               REAL    NOT NULL CHECK (c BETWEEN 0 AND 1),           -- confidence of the extraction
  src             REAL    NOT NULL CHECK (src BETWEEN 0 AND 1),         -- 1.0 live · 0.9 imported · 0.85 memory file
  occurred_at     INTEGER NOT NULL,                 -- moment of the correction (the trigger record)
  status          TEXT    NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending','created','merged','superseded','dropped')),
  lesson_id       TEXT    NULL REFERENCES lessons(id) ON DELETE SET NULL,  -- where it ended up
  cosine          REAL    NULL,                     -- similarity to the lesson it joined
  replaces        TEXT    NULL REFERENCES lesson_candidates(id) ON DELETE SET NULL,  -- re-run of the same moment
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,    -- detect run
  merge_run_id    TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,    -- merge run
  created_at      INTEGER NOT NULL,
  decided_at      INTEGER NULL,
  CHECK ((status = 'pending') = (decided_at IS NULL))
) STRICT;
CREATE INDEX idx_lcd_pending ON lesson_candidates(created_at) WHERE status = 'pending';
CREATE INDEX idx_lcd_lesson  ON lesson_candidates(lesson_id) WHERE lesson_id IS NOT NULL;
CREATE INDEX idx_lcd_moment  ON lesson_candidates(moment_id) WHERE moment_id IS NOT NULL;

-- Which conversations the signal stage has looked at, and up to which record: a conversation is
-- looked at again when it has grown.
CREATE TABLE lesson_scans (
  conversation_id TEXT    PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
  last_record_num INTEGER NOT NULL,
  scanned_at      INTEGER NOT NULL,
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL
) STRICT, WITHOUT ROWID;

-- One moment per trigger record and polarity: a second look at a conversation finds its moments again.
CREATE UNIQUE INDEX idx_cm_trigger ON correction_moments(conversation_id, trigger_record_id, polarity);
CREATE INDEX idx_lsig_record ON lesson_signals(record_id);
