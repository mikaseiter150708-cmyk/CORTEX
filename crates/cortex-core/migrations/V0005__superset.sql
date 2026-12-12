-- V0005__superset.sql: 03 §13 (superset) merged with 02 schema additions (spec/03b), in 03 conventions.
-- Superset views never copy text (P12): they reference records, notes and entities. D-004 lists merges.

CREATE TABLE canvases (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'cnv_*' AND length(id) = 30),
  name       TEXT    NOT NULL,
  file_path  TEXT    NOT NULL UNIQUE,                 -- the .canvas file is the truth for positions
  created_by TEXT    NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE canvas_cards (
  canvas_id   TEXT NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
  card_key    TEXT NOT NULL,                          -- node id inside the .canvas file
  object_type TEXT NULL,
  object_id   TEXT NULL,
  PRIMARY KEY (canvas_id, card_key)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_canvas_cards_obj ON canvas_cards(object_type, object_id);

CREATE TABLE note_blocks (                          -- outliner blocks; "blocks" are the daily seals (D-017 in 01)
  id        TEXT    PRIMARY KEY,
  note_id   TEXT    NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  parent_id TEXT    NULL REFERENCES note_blocks(id) ON DELETE CASCADE,
  sort      INTEGER NOT NULL,
  record_id TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,   -- each block is also a sealed record
  last_seq  INTEGER NULL,
  collapsed INTEGER NOT NULL DEFAULT 0 CHECK (collapsed IN (0,1))
) STRICT;
CREATE INDEX idx_note_blocks_note ON note_blocks(note_id, parent_id, sort);

CREATE TABLE studio_items (                         -- 03 name; 02 studio_outputs merged
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'std_*' AND length(id) = 30),
  kind           TEXT    NOT NULL CHECK (kind IN ('audio_briefing','mind_map','flashcards','quiz','timeline','report','outline')),
  selection_json TEXT    NOT NULL CHECK (json_valid(selection_json)),
  selection_hash BLOB    NOT NULL,
  options_json   TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(options_json)),
  body_json      TEXT    NULL CHECK (body_json IS NULL OR json_valid(body_json)),
  attachment_id  TEXT    NULL REFERENCES attachments(id) ON DELETE SET NULL,
  model          TEXT    NULL,
  dropped_statements INTEGER NOT NULL DEFAULT 0,
  version        INTEGER NOT NULL DEFAULT 1,
  run_id         TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at     INTEGER NOT NULL
) STRICT;

CREATE TABLE review_cards (                         -- 03 name; 02 flashcards merged (highlights + studio cards)
  id            TEXT    PRIMARY KEY CHECK (id GLOB 'card_*' AND length(id) = 31),
  kind          TEXT    NOT NULL CHECK (kind IN ('highlight','flashcard','cloze','lesson')),
  object_type   TEXT    NULL,
  object_id     TEXT    NULL,
  studio_item_id TEXT   NULL REFERENCES studio_items(id) ON DELETE CASCADE,
  front         TEXT    NOT NULL,
  back          TEXT    NOT NULL,
  due_at        INTEGER NULL,
  interval_days INTEGER NOT NULL DEFAULT 0,
  ease          REAL    NOT NULL DEFAULT 2.5,
  reps          INTEGER NOT NULL DEFAULT 0,
  lapses        INTEGER NOT NULL DEFAULT 0,
  needs_review  INTEGER NOT NULL DEFAULT 0 CHECK (needs_review IN (0,1)),
  created_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_cards_due ON review_cards(due_at);

CREATE TABLE review_log (
  card_id TEXT    NOT NULL REFERENCES review_cards(id) ON DELETE CASCADE,
  grade   INTEGER NOT NULL CHECK (grade BETWEEN 0 AND 5),
  at      INTEGER NOT NULL,
  PRIMARY KEY (card_id, at)
) STRICT, WITHOUT ROWID;

CREATE TABLE quiz_attempts (
  id             TEXT    PRIMARY KEY,
  studio_item_id TEXT    NOT NULL REFERENCES studio_items(id) ON DELETE CASCADE,
  answers        TEXT    NOT NULL CHECK (json_valid(answers)),
  score          INTEGER NOT NULL,
  total          INTEGER NOT NULL,
  created_at     INTEGER NOT NULL
) STRICT;

CREATE TABLE research_runs (
  id           TEXT    PRIMARY KEY,
  question     TEXT    NOT NULL,
  depth        TEXT    NOT NULL,
  sent_queries TEXT    NOT NULL CHECK (json_valid(sent_queries)),   -- exactly what left the Mac
  answer       TEXT    NULL CHECK (answer IS NULL OR json_valid(answer)),
  note_id      TEXT    NULL REFERENCES notes(id) ON DELETE SET NULL,
  created_at   INTEGER NOT NULL
) STRICT;

CREATE TABLE research_web_sources (
  run_id     TEXT    NOT NULL REFERENCES research_runs(id) ON DELETE CASCADE,
  idx        INTEGER NOT NULL,
  url        TEXT    NOT NULL,
  title      TEXT    NULL,
  fetched_at INTEGER NOT NULL,
  cache_path TEXT    NULL,
  PRIMARY KEY (run_id, idx)
) STRICT, WITHOUT ROWID;

CREATE TABLE reader_items (                         -- extension of entity type 'article' (03 §13)
  entity_id       TEXT    PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
  conversation_id TEXT    NULL REFERENCES conversations(id) ON DELETE SET NULL,
  url             TEXT    NULL,
  site            TEXT    NULL,
  kind            TEXT    NOT NULL DEFAULT 'article' CHECK (kind IN ('article','pdf','newsletter','epub')),
  saved_at        INTEGER NOT NULL,
  read_at         INTEGER NULL,
  progress        REAL    NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 1),
  attachment_id   TEXT    NULL REFERENCES attachments(id) ON DELETE SET NULL,
  feed_id         TEXT    NULL
) STRICT;

CREATE TABLE highlights (                           -- 03 name; 02 reader_highlights merged; highlight = record
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'hl_*' AND length(id) = 29),
  reader_item_id TEXT    NOT NULL REFERENCES reader_items(entity_id) ON DELETE CASCADE,
  record_id      TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  anchor_json    TEXT    NOT NULL CHECK (json_valid(anchor_json)),
  note_record_id TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,
  last_shown_at  INTEGER NULL,
  created_at     INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_highlights_item ON highlights(reader_item_id);

CREATE TABLE calendar_events (
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'cal_*' AND length(id) = 30),
  ek_identifier  TEXT    NOT NULL UNIQUE,
  calendar       TEXT    NULL,
  title          TEXT    NULL,
  starts_at      INTEGER NOT NULL,
  ends_at        INTEGER NOT NULL,
  tz_min         INTEGER NOT NULL CHECK (tz_min BETWEEN -720 AND 840),
  location       TEXT    NULL,
  attendees_json TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(attendees_json))
) STRICT;
CREATE INDEX idx_cal_starts ON calendar_events(starts_at);

CREATE TABLE meetings (                             -- extension of entity type 'meeting'
  entity_id           TEXT    PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
  conversation_id     TEXT    NULL REFERENCES conversations(id) ON DELETE SET NULL,
  calendar_event_id   TEXT    NULL REFERENCES calendar_events(id) ON DELETE SET NULL,
  audio_attachment_id TEXT    NULL REFERENCES attachments(id) ON DELETE SET NULL,
  started_at          INTEGER NOT NULL,
  ended_at            INTEGER NULL,
  attendees_json      TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(attendees_json)),
  consent_reminder_at INTEGER NULL,
  consent_confirmed   INTEGER NOT NULL DEFAULT 0 CHECK (consent_confirmed IN (0,1)),
  audio_delete_after  INTEGER NULL,
  summary_note_id     TEXT    NULL REFERENCES notes(id) ON DELETE SET NULL,
  status              TEXT    NOT NULL DEFAULT 'recording' CHECK (status IN ('recording','transcribing','done','failed'))
) STRICT;

CREATE TABLE meeting_speakers (
  meeting_id TEXT    NOT NULL REFERENCES meetings(entity_id) ON DELETE CASCADE,
  label      TEXT    NOT NULL,
  entity_id  TEXT    NULL REFERENCES entities(id) ON DELETE SET NULL,
  is_self    INTEGER NOT NULL DEFAULT 0 CHECK (is_self IN (0,1)),
  PRIMARY KEY (meeting_id, label)
) STRICT, WITHOUT ROWID;

CREATE TABLE tasks (                                -- extension of entity type 'task'
  entity_id        TEXT    PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
  status           TEXT    NOT NULL DEFAULT 'suggested' CHECK (status IN ('suggested','open','done','dropped')),
  bucket           TEXT    NOT NULL DEFAULT 'someday' CHECK (bucket IN ('today','upcoming','someday')),
  due_at           INTEGER NULL,
  due_tz_min       INTEGER NULL CHECK (due_tz_min IS NULL OR due_tz_min BETWEEN -720 AND 840),
  remind_at        INTEGER NULL,
  recurrence       TEXT    NULL,
  pinned_today     INTEGER NOT NULL DEFAULT 0 CHECK (pinned_today IN (0,1)),
  done_at          INTEGER NULL,
  done_seq         INTEGER NULL,
  origin_record_id TEXT    NULL REFERENCES records(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX idx_tasks_bucket ON tasks(status, bucket, due_at);

CREATE TABLE journal_days (
  day            TEXT    PRIMARY KEY,
  mood           INTEGER NULL CHECK (mood BETWEEN -2 AND 2),
  location_text  TEXT    NULL,
  photos_json    TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(photos_json)),
  daily_note_id  TEXT    NULL REFERENCES notes(id) ON DELETE SET NULL
) STRICT;

-- Screen Memory: outside the record (00_START), no records, no ledger, own retention
CREATE TABLE screen_captures (
  id             INTEGER PRIMARY KEY,
  captured_at    INTEGER NOT NULL,
  app_bundle     TEXT    NULL,
  window_title   TEXT    NULL,
  text           TEXT    NOT NULL,
  text_fp        BLOB    NOT NULL CHECK (length(text_fp) = 16),
  expires_at     INTEGER NOT NULL,
  kept_record_id TEXT    NULL REFERENCES records(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX idx_screen_expires ON screen_captures(expires_at);
CREATE VIRTUAL TABLE fts_screen USING fts5(
  text, content = 'screen_captures', content_rowid = 'id',
  tokenize = "unicode61 remove_diacritics 2 tokenchars '_'"
);
CREATE TRIGGER screen_fts_ai AFTER INSERT ON screen_captures BEGIN
  INSERT INTO fts_screen(rowid, text) VALUES (NEW.id, NEW.text);
END;
CREATE TRIGGER screen_fts_ad AFTER DELETE ON screen_captures BEGIN
  INSERT INTO fts_screen(fts_screen, rowid, text) VALUES ('delete', OLD.id, OLD.text);
END;

CREATE TABLE publish_sites (                        -- 03 name; 02 published_sites merged
  id                TEXT    PRIMARY KEY CHECK (id GLOB 'pub_*' AND length(id) = 30),
  name              TEXT    NOT NULL,
  out_dir           TEXT    NOT NULL,
  note_ids_json     TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(note_ids_json)),
  with_proofs       INTEGER NOT NULL DEFAULT 0 CHECK (with_proofs IN (0,1)),
  options_json      TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(options_json)),
  last_published_at INTEGER NULL
) STRICT;

CREATE TABLE publish_pages (
  site_id      TEXT    NOT NULL REFERENCES publish_sites(id) ON DELETE CASCADE,
  note_id      TEXT    NOT NULL,
  version      INTEGER NOT NULL,
  content_hash BLOB    NOT NULL CHECK (length(content_hash) = 32),
  record_id    TEXT    NULL,
  published_at INTEGER NOT NULL,
  PRIMARY KEY (site_id, note_id, version)
) STRICT, WITHOUT ROWID;

-- Sync: each device keeps its own chain (00_START); remote chains live in 03 ledger_remote_entries
CREATE TABLE sync_devices (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'dev_*' AND length(id) = 30),
  name        TEXT    NOT NULL,
  public_key  BLOB    NOT NULL,
  is_self     INTEGER NOT NULL DEFAULT 0 CHECK (is_self IN (0,1)),
  status      TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('pending','active','revoked')),
  revoked     INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0,1)),
  added_at    INTEGER NOT NULL,
  removed_at  INTEGER NULL
) STRICT;

CREATE TABLE sync_state (
  device_id       TEXT    PRIMARY KEY REFERENCES sync_devices(id) ON DELETE CASCADE,
  last_pushed_seq INTEGER NOT NULL DEFAULT 0,
  last_pulled_seq INTEGER NOT NULL DEFAULT 0,
  cursor_json     TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(cursor_json)),
  last_applied_at INTEGER NULL
) STRICT;

-- append-only guards for the mirrored chains of other devices (03 §7.6)
CREATE TRIGGER remote_entries_bd_never BEFORE DELETE ON ledger_remote_entries
WHEN NOT EXISTS (SELECT 1 FROM ledger_forget_permit p WHERE p.seq = OLD.seq)
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: delete forbidden'); END;
CREATE TRIGGER remote_entries_bu_never BEFORE UPDATE ON ledger_remote_entries
WHEN NOT EXISTS (SELECT 1 FROM ledger_forget_permit p WHERE p.seq = OLD.seq)
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: update forbidden'); END;
CREATE TRIGGER remote_blocks_bd_never BEFORE DELETE ON remote_blocks
BEGIN SELECT RAISE(ABORT, 'CORTEX_BLOCK_IMMUTABLE: delete forbidden'); END;
CREATE TRIGGER remote_blocks_bu_never BEFORE UPDATE ON remote_blocks
BEGIN SELECT RAISE(ABORT, 'CORTEX_BLOCK_IMMUTABLE: update forbidden'); END;
