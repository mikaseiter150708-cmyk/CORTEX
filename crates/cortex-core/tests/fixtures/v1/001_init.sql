-- CORTEX schema v1. Bi-temporal facts, append-only ledger, provenance for every derived object.

CREATE TABLE sources(
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,                 -- claude_code, claude_export, chatgpt_export, manual, mcp, ...
  label TEXT NOT NULL,
  path_or_url TEXT,
  imported_at TEXT,
  watch INTEGER NOT NULL DEFAULT 0,
  excluded INTEGER NOT NULL DEFAULT 0,
  settings TEXT NOT NULL DEFAULT '{}',
  UNIQUE(kind, path_or_url)
);

CREATE TABLE ingest_cursors(
  source_id INTEGER NOT NULL REFERENCES sources(id),
  file TEXT NOT NULL,
  offset INTEGER NOT NULL,
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  PRIMARY KEY(source_id, file)
);

CREATE TABLE spaces(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  color TEXT NOT NULL,
  icon TEXT,
  ai_access TEXT NOT NULL DEFAULT 'none' CHECK(ai_access IN ('none','local_only','all')),
  description TEXT,
  sort INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE projects(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  path TEXT,
  space_id INTEGER REFERENCES spaces(id),
  status TEXT NOT NULL DEFAULT 'active',
  description TEXT,
  last_active TEXT
);

CREATE TABLE conversations(
  id INTEGER PRIMARY KEY,
  source_id INTEGER NOT NULL REFERENCES sources(id),
  external_id TEXT NOT NULL,
  title TEXT,
  started_at TEXT,
  ended_at TEXT,
  project_id INTEGER REFERENCES projects(id),
  space_id INTEGER REFERENCES spaces(id),
  model TEXT,
  not_mine INTEGER NOT NULL DEFAULT 0,
  meta TEXT NOT NULL DEFAULT '{}',
  UNIQUE(source_id, external_id)
);

CREATE TABLE records(
  id INTEGER PRIMARY KEY,
  conversation_id INTEGER REFERENCES conversations(id),
  source_id INTEGER NOT NULL REFERENCES sources(id),
  external_id TEXT,
  speaker TEXT NOT NULL CHECK(speaker IN ('user','assistant','machine','other')),
  author TEXT NOT NULL CHECK(author IN ('human','machine','quoted','system')),
  reaction TEXT CHECK(reaction IN ('kept','rejected','revised','followed')),
  kind TEXT,
  text TEXT NOT NULL,
  created_at TEXT NOT NULL,           -- claimed time (from the source)
  hour INTEGER, weekday INTEGER,
  space_id INTEGER REFERENCES spaces(id),
  project_id INTEGER REFERENCES projects(id),
  token_count INTEGER NOT NULL DEFAULT 0,
  hash TEXT NOT NULL UNIQUE,          -- dedupe key
  redacted INTEGER NOT NULL DEFAULT 0,
  truncated INTEGER NOT NULL DEFAULT 0,
  ledger_seq INTEGER,
  meta TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX records_created ON records(created_at);
CREATE INDEX records_conv ON records(conversation_id, created_at);
CREATE INDEX records_project ON records(project_id);
CREATE INDEX records_speaker ON records(speaker);

-- the sealed words never change; derived columns (kind, space, project) may
CREATE TRIGGER records_words_immutable BEFORE UPDATE OF text, speaker, author, created_at, conversation_id, source_id, hash ON records
BEGIN SELECT RAISE(ABORT, 'sealed record: amend instead of editing'); END;

CREATE VIRTUAL TABLE fts_records USING fts5(text, content='records', content_rowid='id', tokenize='unicode61 remove_diacritics 2', prefix='2 3');
CREATE TRIGGER records_ai AFTER INSERT ON records BEGIN
  INSERT INTO fts_records(rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER records_ad AFTER DELETE ON records BEGIN
  INSERT INTO fts_records(fts_records, rowid, text) VALUES ('delete', old.id, old.text);
END;

-- secrets found by redaction; the value never leaves this table, never goes to any AI
CREATE TABLE redactions(
  id INTEGER PRIMARY KEY,
  record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  type TEXT NOT NULL,
  value TEXT,
  decision TEXT CHECK(decision IN ('keep','remove')),
  created_at TEXT NOT NULL
);

CREATE TABLE chunks(id INTEGER PRIMARY KEY, record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE, idx INTEGER NOT NULL, text TEXT NOT NULL, token_count INTEGER NOT NULL);
CREATE TABLE embeddings(chunk_id INTEGER NOT NULL REFERENCES chunks(id) ON DELETE CASCADE, model TEXT NOT NULL, dim INTEGER NOT NULL, vector BLOB NOT NULL, PRIMARY KEY(chunk_id, model));

CREATE TABLE entities(id INTEGER PRIMARY KEY, type TEXT NOT NULL, name TEXT NOT NULL, aliases TEXT NOT NULL DEFAULT '[]', summary TEXT, first_seen TEXT, last_seen TEXT, mention_count INTEGER NOT NULL DEFAULT 0, UNIQUE(type, name));
CREATE TABLE facts(
  id INTEGER PRIMARY KEY, subject_entity_id INTEGER REFERENCES entities(id), predicate TEXT NOT NULL,
  object_text TEXT, object_entity_id INTEGER REFERENCES entities(id),
  valid_from TEXT, valid_to TEXT, recorded_at TEXT NOT NULL, confidence REAL NOT NULL DEFAULT 0.5,
  status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','superseded','disputed','retracted')),
  superseded_by INTEGER REFERENCES facts(id), created_by TEXT NOT NULL DEFAULT 'ai', run_id TEXT
);
CREATE TABLE notes(
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, slug TEXT NOT NULL UNIQUE, body_md TEXT NOT NULL,
  space_id INTEGER REFERENCES spaces(id), project_id INTEGER REFERENCES projects(id),
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL, summary TEXT, hub_score REAL NOT NULL DEFAULT 0,
  pinned INTEGER NOT NULL DEFAULT 0, created_by TEXT NOT NULL DEFAULT 'ai', file_path TEXT, run_id TEXT
);
CREATE TABLE lessons(
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, mistake TEXT, correction TEXT, rule TEXT NOT NULL,
  applies_when TEXT, never_when TEXT, examples TEXT NOT NULL DEFAULT '[]',
  severity TEXT NOT NULL DEFAULT 'med' CHECK(severity IN ('low','med','high','critical')),
  lesson_type TEXT NOT NULL DEFAULT 'avoid' CHECK(lesson_type IN ('avoid','keep_doing')),
  confidence REAL NOT NULL DEFAULT 0.5, strength REAL NOT NULL DEFAULT 1.0,
  times_triggered INTEGER NOT NULL DEFAULT 0, times_violated INTEGER NOT NULL DEFAULT 0,
  last_triggered_at TEXT, status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','archived')),
  created_at TEXT NOT NULL, created_by TEXT NOT NULL DEFAULT 'ai', run_id TEXT
);
CREATE TABLE preferences(id INTEGER PRIMARY KEY, statement TEXT NOT NULL, scope TEXT NOT NULL DEFAULT 'global' CHECK(scope IN ('global','space','project')), scope_id INTEGER, strength REAL NOT NULL DEFAULT 1.0, confidence REAL NOT NULL DEFAULT 0.5, status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL, created_by TEXT NOT NULL DEFAULT 'ai');
CREATE TABLE decisions(id INTEGER PRIMARY KEY, title TEXT NOT NULL, decision TEXT NOT NULL, reasoning TEXT, alternatives TEXT NOT NULL DEFAULT '[]', decided_at TEXT, scope TEXT, status TEXT NOT NULL DEFAULT 'active', revisited_at TEXT, created_by TEXT NOT NULL DEFAULT 'ai');
CREATE TABLE links(id INTEGER PRIMARY KEY, from_type TEXT NOT NULL, from_id INTEGER NOT NULL, to_type TEXT NOT NULL, to_id INTEGER NOT NULL, rel TEXT NOT NULL, weight REAL NOT NULL DEFAULT 1.0, created_at TEXT NOT NULL, created_by TEXT NOT NULL DEFAULT 'ai');
CREATE INDEX links_from ON links(from_type, from_id);
CREATE INDEX links_to ON links(to_type, to_id);
CREATE TABLE provenance(object_type TEXT NOT NULL, object_id INTEGER NOT NULL, record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE, quote_start INTEGER, quote_end INTEGER);
CREATE INDEX provenance_obj ON provenance(object_type, object_id);
CREATE TABLE recall_log(id INTEGER PRIMARY KEY, client TEXT, query TEXT, task TEXT, returned TEXT, tokens INTEGER, latency_ms INTEGER, created_at TEXT NOT NULL, helpful INTEGER);
CREATE TABLE jobs(id INTEGER PRIMARY KEY, type TEXT NOT NULL, payload TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'queued', progress REAL NOT NULL DEFAULT 0, error TEXT, created_at TEXT NOT NULL, started_at TEXT, finished_at TEXT, priority INTEGER NOT NULL DEFAULT 0);
CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE saved_tables(id INTEGER PRIMARY KEY, name TEXT NOT NULL, view_config TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE directions(id INTEGER PRIMARY KEY, statement TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('hypothesis','idea','question','plan')), space_id INTEGER, project_id INTEGER, first_seq INTEGER, status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','tested','held','failed','dropped')), outcome_seq INTEGER, created_at TEXT NOT NULL);
CREATE TABLE dead_ends(id INTEGER PRIMARY KEY, statement TEXT NOT NULL, reason TEXT, space_id INTEGER, project_id INTEGER, first_seq INTEGER, created_at TEXT NOT NULL);

-- ===================== the seal =====================
CREATE TABLE ledger_entries(
  seq INTEGER PRIMARY KEY,
  entry_id TEXT NOT NULL UNIQUE,
  record_id INTEGER,
  op TEXT NOT NULL CHECK(op IN ('add','amend','tombstone','outcome','gap','note')),
  refers_to_seq INTEGER,
  author TEXT NOT NULL CHECK(author IN ('human','machine','quoted','system')),
  reaction TEXT,
  content_hash BLOB NOT NULL,
  salt BLOB,
  sealed_at TEXT NOT NULL,
  claimed_at TEXT,
  prev_hash BLOB NOT NULL,
  entry_hash BLOB NOT NULL
);
CREATE INDEX ledger_record ON ledger_entries(record_id);
CREATE INDEX ledger_refers ON ledger_entries(refers_to_seq);

-- several blocks per day are allowed ("seal now"); a block is a contiguous seq range
CREATE TABLE blocks(
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  first_seq INTEGER NOT NULL,
  last_seq INTEGER NOT NULL,
  size INTEGER NOT NULL,
  merkle_root BLOB NOT NULL,
  block_salt BLOB NOT NULL,
  fingerprint BLOB NOT NULL,
  sealed_at TEXT NOT NULL
);
CREATE INDEX blocks_day ON blocks(day);

-- public time stamps, one row per service result (append-only, pending → confirmed = new row)
CREATE TABLE block_stamps(
  id INTEGER PRIMARY KEY,
  block_id INTEGER NOT NULL REFERENCES blocks(id),
  service TEXT NOT NULL,
  url TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('pending','confirmed')),
  token BLOB NOT NULL,
  requested_at TEXT NOT NULL,
  stamped_at TEXT
);

CREATE TRIGGER ledger_no_update BEFORE UPDATE ON ledger_entries BEGIN SELECT RAISE(ABORT, 'ledger is append-only'); END;
CREATE TRIGGER ledger_no_delete BEFORE DELETE ON ledger_entries BEGIN SELECT RAISE(ABORT, 'ledger is append-only'); END;
CREATE TRIGGER blocks_no_update BEFORE UPDATE ON blocks BEGIN SELECT RAISE(ABORT, 'blocks are sealed'); END;
CREATE TRIGGER blocks_no_delete BEFORE DELETE ON blocks BEGIN SELECT RAISE(ABORT, 'blocks are sealed'); END;
CREATE TRIGGER stamps_no_update BEFORE UPDATE ON block_stamps BEGIN SELECT RAISE(ABORT, 'stamps are append-only'); END;
CREATE TRIGGER stamps_no_delete BEFORE DELETE ON block_stamps BEGIN SELECT RAISE(ABORT, 'stamps are append-only'); END;

INSERT INTO spaces(name, color, sort) VALUES
  ('Business', '#7B5CFF', 1), ('Building', '#B266FF', 2), ('Writing', '#FF4FD8', 3),
  ('Money', '#E6E6F0', 4), ('Home', '#9A8CFF', 5), ('Medical', '#4CFF9A', 6), ('Resume', '#FF6B9E', 7);
UPDATE spaces SET ai_access = 'none' WHERE name = 'Medical';
INSERT INTO sources(kind, label, path_or_url) VALUES ('manual', 'Quick capture', NULL);
