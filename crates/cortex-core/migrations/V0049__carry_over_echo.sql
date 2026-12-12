-- Carry over (spec 25 §6, D-073): the echo rule of 04 §7.2. A `<cortex_memory …>` block inside a
-- message of the person is a span `author = machine`, reason `cortex_memory_echo`, with
-- `meta.recall_id` when the block names one. SQLite cannot change a CHECK, so the table is rebuilt
-- (it holds only offsets, never text; nothing wrote it before this version).
CREATE TABLE authorship_spans_v49 (
  record_id  TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  start_char INTEGER NOT NULL CHECK (start_char >= 0),
  end_char   INTEGER NOT NULL,
  author     TEXT    NOT NULL CHECK (author IN ('human','machine','quoted')),
  reason     TEXT    NOT NULL CHECK (reason IN ('blockquote','pasted_log','pasted_ai_answer','quotation','pasted_email','user','ai','cortex_memory_echo')),
  source_record_id TEXT NULL REFERENCES records(id) ON DELETE SET NULL,
  created_by TEXT    NOT NULL CHECK (created_by IN ('rules','ai','user')),
  meta       TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(meta)),
  PRIMARY KEY (record_id, start_char),
  CHECK (end_char > start_char)
) STRICT, WITHOUT ROWID;
INSERT INTO authorship_spans_v49(record_id, start_char, end_char, author, reason, source_record_id, created_by)
  SELECT record_id, start_char, end_char, author, reason, source_record_id, created_by FROM authorship_spans;
DROP TABLE authorship_spans;
ALTER TABLE authorship_spans_v49 RENAME TO authorship_spans;
CREATE INDEX idx_spans_reason ON authorship_spans(reason) WHERE reason = 'cortex_memory_echo';

-- Records of the person written before this version: the first block of each (the derivations
-- blank every block by the same rule when they read, whatever this table holds).
INSERT OR IGNORE INTO authorship_spans(record_id, start_char, end_char, author, reason, created_by)
  SELECT id, instr(text, '<cortex_memory') - 1,
         CASE WHEN instr(substr(text, instr(text, '<cortex_memory')), '</cortex_memory>') > 0
              THEN instr(text, '<cortex_memory') - 1 + instr(substr(text, instr(text, '<cortex_memory')), '</cortex_memory>') - 1 + 16
              ELSE length(text) END,
         'machine', 'cortex_memory_echo', 'rules'
    FROM records
   WHERE speaker = 'user' AND instr(text, '<cortex_memory') > 0
     AND substr(text, instr(text, '<cortex_memory') + 14, 1) IN (' ', '>', char(10), char(9), char(13));
