-- V0003__operations.sql: 03 §12–14 (organisation, operations) merged with the schema additions of
-- 04, 05, 06, 07 collected in spec/03b. Conventions of 03 everywhere: STRICT, prefixed TEXT ids,
-- UTC milliseconds, created_by values from 03 §5. Merges and renames: docs/DECISIONS.md D-004.

-- ===================================================================== organisation (03 §12)
CREATE TABLE folders (
  id            TEXT    PRIMARY KEY CHECK (id GLOB 'fld_*' AND length(id) = 30),
  name          TEXT    NOT NULL,
  parent_id     TEXT    NULL REFERENCES folders(id) ON DELETE SET NULL,
  space_id      TEXT    NULL REFERENCES spaces(id)  ON DELETE SET NULL,
  origin        TEXT    NOT NULL CHECK (origin IN ('ai','user','merge')),
  renamed_by_user INTEGER NOT NULL DEFAULT 0 CHECK (renamed_by_user IN (0,1)),
  entry_count   INTEGER NOT NULL DEFAULT 0,
  color         TEXT    NULL CHECK (color IS NULL OR color GLOB '#[0-9A-F][0-9A-F][0-9A-F][0-9A-F][0-9A-F][0-9A-F]'),
  sort          INTEGER NOT NULL DEFAULT 0,
  merged_into   TEXT    NULL REFERENCES folders(id) ON DELETE SET NULL,
  centroid      BLOB    NULL,                     -- mean embedding of members (05 auto folders)
  run_id        TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_by    TEXT    NOT NULL,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_folders_parent ON folders(parent_id, sort);

CREATE TABLE folder_membership (                   -- 03 name; 05 "folder_items" merged (D-004)
  folder_id   TEXT    NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  is_primary  INTEGER NOT NULL DEFAULT 1 CHECK (is_primary IN (0,1)),
  confidence  REAL    NULL CHECK (confidence BETWEEN 0 AND 1),
  created_by  TEXT    NOT NULL,
  run_id      TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL,
  PRIMARY KEY (folder_id, object_type, object_id)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX idx_folder_primary ON folder_membership(object_type, object_id) WHERE is_primary = 1;

CREATE TABLE schemas (                              -- 03 name; 05 "tag_schemas" merged (D-004)
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'sch_*' AND length(id) = 30),
  name        TEXT    NOT NULL,
  description TEXT    NULL,
  version     INTEGER NOT NULL DEFAULT 1,
  definition  TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(definition)),
  created_by  TEXT    NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE schema_labels (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'lbl_*' AND length(id) = 30),
  schema_id   TEXT    NOT NULL REFERENCES schemas(id) ON DELETE CASCADE,
  label       TEXT    NOT NULL,
  description TEXT    NULL,
  sort        INTEGER NOT NULL DEFAULT 0,
  UNIQUE (schema_id, label)
) STRICT;

CREATE TABLE tags (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'tag_*' AND length(id) = 30),
  name       TEXT    NOT NULL UNIQUE COLLATE NOCASE,
  label_id   TEXT    NULL REFERENCES schema_labels(id) ON DELETE SET NULL,
  created_by TEXT    NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE taggings (
  tag_id      TEXT    NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  run_id      TEXT    NULL REFERENCES derivation_runs(id) ON DELETE CASCADE,
  confidence  REAL    NULL CHECK (confidence BETWEEN 0 AND 1),
  created_by  TEXT    NOT NULL,
  created_at  INTEGER NOT NULL,
  PRIMARY KEY (tag_id, object_type, object_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_taggings_obj ON taggings(object_type, object_id);
CREATE INDEX idx_taggings_run ON taggings(run_id) WHERE run_id IS NOT NULL;

CREATE TABLE collections (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'col_*' AND length(id) = 30),
  name        TEXT    NOT NULL,
  type_key    TEXT    NULL REFERENCES entity_types(key) ON DELETE SET NULL,
  filter_json TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(filter_json)),
  view        TEXT    NOT NULL DEFAULT 'table' CHECK (view IN ('table','board','calendar','gallery','list')),
  view_config TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(view_config)),
  created_by  TEXT    NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE inbox_items (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'inb_*' AND length(id) = 30),
  kind         TEXT    NOT NULL,     -- conflict, space_unsure, entity_merge, lesson_conflict, note_update, outcome_check,
                                     -- folder_name, folder_merge, predicate_proposal, reprocess_summary, redaction
  object_type  TEXT    NULL,
  object_id    TEXT    NULL,
  payload_json TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(payload_json)),
  status       TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open','resolved','dismissed','snoozed')),
  priority     INTEGER NOT NULL DEFAULT 0,
  resolution   TEXT    NULL CHECK (resolution IS NULL OR json_valid(resolution)),
  snoozed_until INTEGER NULL,
  created_at   INTEGER NOT NULL,
  resolved_at  INTEGER NULL
) STRICT;
CREATE INDEX idx_inbox_open ON inbox_items(status, priority DESC, created_at) WHERE status = 'open';
CREATE INDEX idx_inbox_obj ON inbox_items(object_type, object_id);

CREATE TABLE action_log (                          -- 03 name; 05 undo_log + 07 undo_actions merged (D-004)
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'act_*' AND length(id) = 30),
  actor        TEXT    NOT NULL,     -- 'user', 'your-ai', 'agent:claude-code'
  client_id    TEXT    NULL,
  command      TEXT    NOT NULL,     -- tool or UI command name
  params_json  TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(params_json)),
  inverse_json TEXT    NOT NULL CHECK (json_valid(inverse_json)),
  banner_text  TEXT    NULL,
  ledger_seq   INTEGER NULL,
  created_at   INTEGER NOT NULL,
  undoable_until INTEGER NULL,
  undone_at    INTEGER NULL
) STRICT;
CREATE INDEX idx_action_recent ON action_log(created_at DESC);

-- ===================================================================== operations (03 §14, 04 §8)
CREATE TABLE jobs (
  id              TEXT    PRIMARY KEY CHECK (id GLOB 'job_*' AND length(id) = 30),
  type            TEXT    NOT NULL,
  payload         TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(payload)),
  status          TEXT    NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','running','paused','blocked','retry_wait',
                                                                       'waiting_budget','waiting_approval','done','failed','cancelled')),
  priority        INTEGER NOT NULL DEFAULT 0,
  progress        REAL    NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 1),
  progress_detail TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(progress_detail)),   -- {"done":1204,"total":9880,"unit":"records"}
  checkpoint      TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(checkpoint)),
  attempts        INTEGER NOT NULL DEFAULT 0,
  max_attempts    INTEGER NOT NULL DEFAULT 6,
  next_run_at     INTEGER NULL,
  lease_owner     TEXT    NULL,
  lease_until     INTEGER NULL,
  error           TEXT    NULL,
  error_kind      TEXT    NULL CHECK (error_kind IN ('transient','permanent','needs_user')),
  error_code      TEXT    NULL,
  dedupe_key      TEXT    NULL,
  parent_job_id   TEXT    NULL REFERENCES jobs(id) ON DELETE SET NULL,
  source_id       TEXT    NULL REFERENCES sources(id) ON DELETE SET NULL,
  created_at      INTEGER NOT NULL,
  started_at      INTEGER NULL,
  finished_at     INTEGER NULL
) STRICT;
CREATE UNIQUE INDEX idx_jobs_dedupe_active ON jobs(dedupe_key)
  WHERE dedupe_key IS NOT NULL AND status NOT IN ('done','failed','cancelled');
CREATE INDEX idx_jobs_pick ON jobs(status, priority DESC, created_at);
CREATE INDEX idx_jobs_parent ON jobs(parent_job_id) WHERE parent_job_id IS NOT NULL;

CREATE TABLE settings (
  key        TEXT    PRIMARY KEY,
  value      TEXT    NOT NULL CHECK (json_valid(value)),
  updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE saved_tables (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'tbl_*' AND length(id) = 30),
  name        TEXT    NOT NULL,
  view_config TEXT    NOT NULL CHECK (json_valid(view_config)),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE exclusion_rules (                     -- 03 columns + 04 parser fields (D-004)
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'exc_*' AND length(id) = 30),
  kind       TEXT    NOT NULL,                       -- 'source','folder','project','keyword','chat','rule'
  pattern    TEXT    NOT NULL,                       -- rule text as written
  parsed     TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(parsed)),
  action     TEXT    NOT NULL CHECK (action IN ('keep_out','hide','seal_only')),
  scope      TEXT    NOT NULL DEFAULT 'all',
  retroactive INTEGER NOT NULL DEFAULT 0 CHECK (retroactive IN (0,1)),
  enabled    INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  hits       INTEGER NOT NULL DEFAULT 0,
  ledger_seq INTEGER NULL,
  created_by TEXT    NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE forget_log (                          -- 03 name; 06 forget_operations merged (D-004)
  id            TEXT    PRIMARY KEY CHECK (id GLOB 'frg_*' AND length(id) = 30),
  scope         TEXT    NOT NULL,                    -- 'record','conversation','source','entity', no content
  counts_json   TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(counts_json)),
  status        TEXT    NOT NULL DEFAULT 'planned' CHECK (status IN ('planned','done','failed')),
  tombstone_seq INTEGER NULL,
  requested_at  INTEGER NOT NULL,
  executed_at   INTEGER NULL,
  created_at    INTEGER NOT NULL
) STRICT;

-- counters per trigger (03 §14, queries 19.5–19.7); only visible records count
CREATE TABLE space_stats (
  space_key    TEXT    PRIMARY KEY,                  -- '' = Unsorted, else spc_…
  record_count INTEGER NOT NULL DEFAULT 0,
  note_count   INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;

CREATE TABLE activity_buckets (
  local_day TEXT    NOT NULL,
  hour      INTEGER NOT NULL,
  space_key TEXT    NOT NULL,
  speaker   TEXT    NOT NULL,
  kind_key  TEXT    NOT NULL,                        -- '' when unclassified
  author    TEXT    NOT NULL,
  n         INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (local_day, hour, space_key, speaker, kind_key, author)
) STRICT, WITHOUT ROWID;

CREATE TRIGGER records_stats_ai AFTER INSERT ON records WHEN NEW.is_current = 1 AND NEW.hidden = 0
BEGIN
  INSERT INTO space_stats(space_key, record_count) VALUES (coalesce(NEW.space_id, ''), 1)
    ON CONFLICT(space_key) DO UPDATE SET record_count = record_count + 1;
  INSERT INTO activity_buckets(local_day, hour, space_key, speaker, kind_key, author, n)
    VALUES (NEW.local_day, NEW.hour, coalesce(NEW.space_id, ''), NEW.speaker, coalesce(NEW.kind, ''), NEW.author, 1)
    ON CONFLICT DO UPDATE SET n = n + 1;
END;

CREATE TRIGGER records_stats_ad AFTER DELETE ON records WHEN OLD.is_current = 1 AND OLD.hidden = 0
BEGIN
  UPDATE space_stats SET record_count = record_count - 1 WHERE space_key = coalesce(OLD.space_id, '');
  UPDATE activity_buckets SET n = n - 1
   WHERE local_day = OLD.local_day AND hour = OLD.hour AND space_key = coalesce(OLD.space_id, '')
     AND speaker = OLD.speaker AND kind_key = coalesce(OLD.kind, '') AND author = OLD.author;
END;

CREATE TRIGGER records_stats_au AFTER UPDATE OF is_current, hidden, space_id, kind ON records
WHEN (OLD.is_current = 1 AND OLD.hidden = 0) OR (NEW.is_current = 1 AND NEW.hidden = 0)
BEGIN
  UPDATE space_stats SET record_count = record_count - 1
   WHERE space_key = coalesce(OLD.space_id, '') AND OLD.is_current = 1 AND OLD.hidden = 0;
  UPDATE activity_buckets SET n = n - 1
   WHERE OLD.is_current = 1 AND OLD.hidden = 0 AND local_day = OLD.local_day AND hour = OLD.hour
     AND space_key = coalesce(OLD.space_id, '') AND speaker = OLD.speaker AND kind_key = coalesce(OLD.kind, '') AND author = OLD.author;
  INSERT INTO space_stats(space_key, record_count)
    SELECT coalesce(NEW.space_id, ''), 1 WHERE NEW.is_current = 1 AND NEW.hidden = 0
    ON CONFLICT(space_key) DO UPDATE SET record_count = record_count + 1;
  INSERT INTO activity_buckets(local_day, hour, space_key, speaker, kind_key, author, n)
    SELECT NEW.local_day, NEW.hour, coalesce(NEW.space_id, ''), NEW.speaker, coalesce(NEW.kind, ''), NEW.author, 1
     WHERE NEW.is_current = 1 AND NEW.hidden = 0
    ON CONFLICT DO UPDATE SET n = n + 1;
END;

CREATE TRIGGER notes_stats_ai AFTER INSERT ON notes
BEGIN
  INSERT INTO space_stats(space_key, note_count) VALUES (coalesce(NEW.space_id, ''), 1)
    ON CONFLICT(space_key) DO UPDATE SET note_count = note_count + 1;
END;
CREATE TRIGGER notes_stats_ad AFTER DELETE ON notes
BEGIN
  UPDATE space_stats SET note_count = note_count - 1 WHERE space_key = coalesce(OLD.space_id, '');
END;
CREATE TRIGGER notes_stats_au AFTER UPDATE OF space_id ON notes WHEN OLD.space_id IS NOT NEW.space_id
BEGIN
  UPDATE space_stats SET note_count = note_count - 1 WHERE space_key = coalesce(OLD.space_id, '');
  INSERT INTO space_stats(space_key, note_count) VALUES (coalesce(NEW.space_id, ''), 1)
    ON CONFLICT(space_key) DO UPDATE SET note_count = note_count + 1;
END;

-- projects.last_active (03 §10.2)
CREATE TRIGGER records_project_active AFTER INSERT ON records WHEN NEW.project_id IS NOT NULL
BEGIN
  UPDATE projects SET last_active = max(coalesce(last_active, 0), NEW.created_at),
                      first_active = min(coalesce(first_active, NEW.created_at), NEW.created_at)
   WHERE id = NEW.project_id;
END;

-- ===================================================================== ingestion additions (04)
ALTER TABLE sources ADD COLUMN discovered_at INTEGER;
ALTER TABLE sources ADD COLUMN last_scan_at INTEGER;
ALTER TABLE sources ADD COLUMN later_until INTEGER;
ALTER TABLE sources ADD COLUMN self_identity TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(self_identity));
ALTER TABLE sources ADD COLUMN parser_version INTEGER;
ALTER TABLE sources ADD COLUMN last_error_code TEXT;
ALTER TABLE ingest_cursors ADD COLUMN sha256 BLOB;
ALTER TABLE ingest_cursors ADD COLUMN last_imported_at INTEGER;
ALTER TABLE conversations ADD COLUMN url TEXT;
ALTER TABLE records ADD COLUMN ai_excluded INTEGER NOT NULL DEFAULT 0 CHECK (ai_excluded IN (0,1));   -- seal_only rule
ALTER TABLE records ADD COLUMN client_id TEXT;                                                        -- writing agent (07)
ALTER TABLE redactions ADD COLUMN masked TEXT;              -- 'sk-ant-…3f9a' for the UI, never the full value
ALTER TABLE redactions ADD COLUMN rule_id TEXT;
ALTER TABLE redactions ADD COLUMN post_scan INTEGER NOT NULL DEFAULT 0 CHECK (post_scan IN (0,1));

CREATE TABLE redaction_allowlist (
  value_sha256 BLOB    PRIMARY KEY CHECK (length(value_sha256) = 32),
  secret_type  TEXT    NOT NULL,
  created_at   INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE redaction_rules (
  id          TEXT    PRIMARY KEY,                    -- 'builtin:anthropic_key' or 'rr_<ULID>'
  secret_type TEXT    NOT NULL,
  pattern     TEXT    NOT NULL,
  enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  builtin     INTEGER NOT NULL DEFAULT 0 CHECK (builtin IN (0,1)),
  created_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE live_gaps (
  id         INTEGER PRIMARY KEY,
  started_at INTEGER NOT NULL,
  ended_at   INTEGER NULL,
  reason     TEXT    NOT NULL CHECK (reason IN ('user','service_down','low_disk')),
  start_seq  INTEGER NULL,
  end_seq    INTEGER NULL
) STRICT;

CREATE TABLE export_requests (
  id           INTEGER PRIMARY KEY,
  service      TEXT    NOT NULL CHECK (service IN ('chatgpt','claude','gemini')),
  requested_at INTEGER NOT NULL,
  status       TEXT    NOT NULL CHECK (status IN ('waiting','matched','expired','cancelled')),
  matched_path TEXT    NULL,
  matched_at   INTEGER NULL,
  job_id       TEXT    NULL REFERENCES jobs(id) ON DELETE SET NULL
) STRICT;

CREATE TABLE seen_downloads (
  fingerprint BLOB    PRIMARY KEY CHECK (length(fingerprint) = 32),
  path        TEXT    NOT NULL,
  kind        TEXT    NULL,
  seen_at     INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- ===================================================================== memory additions (05)
ALTER TABLE entities ADD COLUMN description TEXT;
ALTER TABLE facts ADD COLUMN superseded_at INTEGER;
ALTER TABLE facts ADD COLUMN object_norm TEXT;
ALTER TABLE lessons ADD COLUMN category TEXT CHECK (category IS NULL OR category IN ('behavior','style','process','technical','safety','communication'));
ALTER TABLE lessons ADD COLUMN scope TEXT NOT NULL DEFAULT 'global' CHECK (scope IN ('global','space','project'));
ALTER TABLE lessons ADD COLUMN triggers TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(triggers));   -- {keywords,tools,commands,file_globs}
ALTER TABLE lessons ADD COLUMN reviewed INTEGER NOT NULL DEFAULT 0 CHECK (reviewed IN (0,1));
ALTER TABLE preferences ADD COLUMN topic TEXT;
ALTER TABLE preferences ADD COLUMN superseded_by TEXT REFERENCES preferences(id) ON DELETE SET NULL;
ALTER TABLE decisions ADD COLUMN reverses TEXT REFERENCES decisions(id) ON DELETE SET NULL;
ALTER TABLE directions ADD COLUMN author TEXT CHECK (author IS NULL OR author IN ('human','machine','joint'));
ALTER TABLE directions ADD COLUMN confidence REAL CHECK (confidence IS NULL OR confidence BETWEEN 0 AND 1);
ALTER TABLE dead_ends ADD COLUMN kind TEXT CHECK (kind IS NULL OR kind IN ('failed_attempt','rejected_option','abandoned_plan','disproved_hypothesis'));
ALTER TABLE dead_ends ADD COLUMN confidence REAL CHECK (confidence IS NULL OR confidence BETWEEN 0 AND 1);
ALTER TABLE notes ADD COLUMN note_kind TEXT CHECK (note_kind IS NULL OR note_kind IN ('area_hub','project','entity','topic','user','manual','imported','daily'));
ALTER TABLE notes ADD COLUMN status_word TEXT;
ALTER TABLE notes ADD COLUMN target_type TEXT;
ALTER TABLE notes ADD COLUMN target_id TEXT;
ALTER TABLE recall_log ADD COLUMN session_id TEXT;
ALTER TABLE recall_log ADD COLUMN mode TEXT;
ALTER TABLE recall_log ADD COLUMN degraded TEXT CHECK (degraded IS NULL OR json_valid(degraded));
ALTER TABLE recall_log ADD COLUMN cache_hit INTEGER NOT NULL DEFAULT 0 CHECK (cache_hit IN (0,1));
ALTER TABLE recall_log ADD COLUMN conv_key TEXT;

CREATE TABLE ai_accounts (
  id                 TEXT    PRIMARY KEY CHECK (id GLOB 'acc_*' AND length(id) = 30),
  provider           TEXT    NOT NULL,           -- key itself only in the keychain
  billing            TEXT    NOT NULL CHECK (billing IN ('metered','quota','free_local')),
  monthly_cap        REAL    NULL,
  currency           TEXT    NOT NULL DEFAULT 'USD',
  quota_window_hours INTEGER NOT NULL DEFAULT 5,
  quota_tokens       INTEGER NULL,
  quota_share        REAL    NOT NULL DEFAULT 0.30,
  max_busy_minutes_per_day INTEGER NOT NULL DEFAULT 240,
  paused_until       INTEGER NULL,
  created_at         INTEGER NOT NULL
) STRICT;

CREATE TABLE ai_usage (
  id                 INTEGER PRIMARY KEY,
  account_id         TEXT    NOT NULL REFERENCES ai_accounts(id) ON DELETE CASCADE,
  run_id             TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  job_id             TEXT    NULL,
  step               TEXT    NOT NULL,
  model              TEXT    NOT NULL,
  tokens_in          INTEGER NOT NULL DEFAULT 0,
  tokens_cached      INTEGER NOT NULL DEFAULT 0,
  tokens_cache_write INTEGER NOT NULL DEFAULT 0,
  tokens_out         INTEGER NOT NULL DEFAULT 0,
  batch_api          INTEGER NOT NULL DEFAULT 0 CHECK (batch_api IN (0,1)),
  cost_usd           REAL    NOT NULL,
  at                 INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_ai_usage_month ON ai_usage(account_id, at);

CREATE TABLE run_estimates (
  id           TEXT    PRIMARY KEY,
  scope        TEXT    NOT NULL CHECK (json_valid(scope)),
  steps        TEXT    NOT NULL CHECK (json_valid(steps)),
  tokens_in    INTEGER NULL,
  tokens_out   INTEGER NULL,
  cost_low     REAL    NULL,
  cost_high    REAL    NULL,
  duration_s   INTEGER NULL,
  batch_option TEXT    NULL CHECK (batch_option IS NULL OR json_valid(batch_option)),
  status       TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','declined','expired')),
  created_at   INTEGER NOT NULL,
  decided_at   INTEGER NULL
) STRICT;

CREATE TABLE lesson_signals (
  id              INTEGER PRIMARY KEY,
  record_id       TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  conversation_id TEXT    NULL REFERENCES conversations(id) ON DELETE CASCADE,
  signal          TEXT    NOT NULL,
  weight          REAL    NOT NULL,
  polarity        TEXT    NOT NULL CHECK (polarity IN ('avoid','keep_doing')),
  detected_at     INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_lsig_conv ON lesson_signals(conversation_id);

CREATE TABLE correction_moments (
  id                 TEXT    PRIMARY KEY,
  conversation_id    TEXT    NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  trigger_record_id  TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  mistake_record_id  TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,
  original_instruction_record_id TEXT NULL REFERENCES records(id) ON DELETE SET NULL,
  score              REAL    NOT NULL,
  polarity           TEXT    NOT NULL CHECK (polarity IN ('avoid','keep_doing')),
  strong             INTEGER NOT NULL DEFAULT 0 CHECK (strong IN (0,1)),
  status             TEXT    NOT NULL CHECK (status IN ('candidate','extracted','rejected','merged')),
  reject_reason      TEXT    NULL,
  lesson_id          TEXT    NULL REFERENCES lessons(id) ON DELETE SET NULL,
  run_id             TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at         INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_cm_status ON correction_moments(status, created_at);

CREATE TABLE note_statements (
  id          TEXT    PRIMARY KEY,
  note_id     TEXT    NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  section     TEXT    NOT NULL,
  ord         INTEGER NOT NULL,
  text        TEXT    NOT NULL,
  revises     TEXT    NULL REFERENCES note_statements(id) ON DELETE SET NULL,
  created_rev INTEGER NOT NULL,
  retired_at  INTEGER NULL,
  run_id      TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_nst_note ON note_statements(note_id, section, ord);

CREATE TABLE note_statement_evidence (
  statement_id TEXT    NOT NULL REFERENCES note_statements(id) ON DELETE CASCADE,
  ord          INTEGER NOT NULL,
  record_id    TEXT    NULL REFERENCES records(id) ON DELETE CASCADE,
  speaker      TEXT    NULL,
  quote_start  INTEGER NULL,
  quote_end    INTEGER NULL,
  object_type  TEXT    NULL,
  object_id    TEXT    NULL,
  PRIMARY KEY (statement_id, ord),
  CHECK ((record_id IS NOT NULL AND quote_start IS NOT NULL AND quote_end > quote_start) OR object_id IS NOT NULL)
) STRICT, WITHOUT ROWID;

CREATE TABLE bridges (
  id          TEXT    PRIMARY KEY,
  a_type      TEXT    NOT NULL, a_id TEXT NOT NULL,
  c_type      TEXT    NOT NULL, c_id TEXT NOT NULL,
  via         TEXT    NULL CHECK (via IS NULL OR json_valid(via)),
  score       REAL    NULL,
  judge_score INTEGER NULL,
  idea        TEXT    NULL,
  status      TEXT    NOT NULL CHECK (status IN ('candidate','shown','useful','not_useful')),
  shown_on    TEXT    NULL,
  run_id      TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL,
  UNIQUE (a_type, a_id, c_type, c_id)
) STRICT;

CREATE TABLE briefs (
  day        TEXT    PRIMARY KEY,
  payload    TEXT    NOT NULL CHECK (json_valid(payload)),
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE eval_runs (
  id          TEXT    PRIMARY KEY,
  kind        TEXT    NOT NULL CHECK (kind IN ('lesson_replay','recall','longmemeval','extraction')),
  config      TEXT    NOT NULL CHECK (json_valid(config)),
  metrics     TEXT    NULL CHECK (metrics IS NULL OR json_valid(metrics)),
  report_path TEXT    NULL,
  cost_usd    REAL    NULL,
  status      TEXT    NULL,
  started_at  INTEGER NULL,
  finished_at INTEGER NULL
) STRICT;

CREATE TABLE eval_cases (
  id       TEXT    PRIMARY KEY,
  run_id   TEXT    NOT NULL REFERENCES eval_runs(id) ON DELETE CASCADE,
  case_key TEXT    NOT NULL,
  input    TEXT    NULL, expected TEXT NULL, output TEXT NULL, verdict TEXT NULL,
  score    REAL    NULL,
  cost_usd REAL    NULL
) STRICT;

CREATE TABLE recall_gold (
  id                   TEXT    PRIMARY KEY,
  query                TEXT    NOT NULL,
  project_id           TEXT    NULL,
  category             TEXT    NOT NULL,
  relevant             TEXT    NOT NULL CHECK (json_valid(relevant)),
  must_include_lessons TEXT    NULL CHECK (must_include_lessons IS NULL OR json_valid(must_include_lessons)),
  as_of                INTEGER NULL,
  created_by           TEXT    NOT NULL,
  created_at           INTEGER NOT NULL
) STRICT;

-- ===================================================================== seal and security additions (06)
ALTER TABLE block_timestamps ADD COLUMN kind TEXT NOT NULL DEFAULT 'initial' CHECK (kind IN ('initial','renewal','resubmit'));
ALTER TABLE block_timestamps ADD COLUMN renews_id TEXT REFERENCES block_timestamps(id);
ALTER TABLE block_timestamps ADD COLUMN request_digest BLOB;
ALTER TABLE block_timestamps ADD COLUMN nonce BLOB;
ALTER TABLE block_timestamps ADD COLUMN tsa_chain_pem TEXT;
ALTER TABLE block_timestamps ADD COLUMN revocation_info BLOB;
ALTER TABLE block_timestamps ADD COLUMN bitcoin_block_hash TEXT;
ALTER TABLE block_timestamps ADD COLUMN bitcoin_header BLOB;
ALTER TABLE block_timestamps ADD COLUMN next_attempt_at INTEGER;

CREATE TABLE ledger_payloads (                     -- 06: sealed envelope of non-record content
  seq      INTEGER PRIMARY KEY REFERENCES ledger_entries(seq),
  envelope BLOB    NOT NULL
) STRICT;
CREATE TRIGGER payload_no_update BEFORE UPDATE ON ledger_payloads
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: payload immutable'); END;
CREATE TRIGGER payload_delete_only_forget BEFORE DELETE ON ledger_payloads
WHEN NOT EXISTS (SELECT 1 FROM ledger_forget_permit p WHERE p.seq = OLD.seq)
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: payload delete needs forget permit'); END;

CREATE TABLE ledger_verifications (
  id              INTEGER PRIMARY KEY,
  started_at      INTEGER NOT NULL,
  finished_at     INTEGER NULL,
  scope           TEXT    NOT NULL,
  result          TEXT    NULL CHECK (result IN ('ok','warning','broken','error')),
  first_bad_seq   INTEGER NULL,
  entries_checked INTEGER NULL,
  findings        TEXT    NULL CHECK (findings IS NULL OR json_valid(findings))
) STRICT;

CREATE TABLE ledger_verify_days (
  verification_id INTEGER NOT NULL REFERENCES ledger_verifications(id) ON DELETE CASCADE,
  day             TEXT    NOT NULL,
  status          TEXT    NOT NULL CHECK (status IN ('ok','warning','broken','unsealed')),
  detail          TEXT    NULL CHECK (detail IS NULL OR json_valid(detail)),
  PRIMARY KEY (verification_id, day)
) STRICT, WITHOUT ROWID;

CREATE TABLE egress_routes (
  route      TEXT    PRIMARY KEY,                    -- ai_provider, timestamp, web_search, backup, proxy, extension, sync, publish, update
  enabled    INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)),
  enabled_at INTEGER NULL,
  config     TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(config))
) STRICT;

CREATE TABLE egress_log (
  id               INTEGER PRIMARY KEY,
  route            TEXT    NOT NULL,
  destination_host TEXT    NULL,
  client_id        TEXT    NULL,
  bytes            INTEGER NULL,
  segments         INTEGER NULL,
  withheld         INTEGER NULL,
  outcome          TEXT    NOT NULL CHECK (outcome IN ('sent','blocked','failed')),
  created_at       INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_egress_route ON egress_log(route, created_at);

CREATE TABLE sealed_markers (
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  category    TEXT    NOT NULL CHECK (category IN ('health','third_party','user_sealed')),
  source      TEXT    NOT NULL CHECK (source IN ('auto','user','inherited')),
  created_at  INTEGER NOT NULL,
  PRIMARY KEY (object_type, object_id, category)
) STRICT, WITHOUT ROWID;

CREATE TABLE sealed_shingles (h INTEGER PRIMARY KEY) STRICT, WITHOUT ROWID;

CREATE TABLE blob_keys (
  blob_id TEXT PRIMARY KEY,
  key     BLOB NOT NULL
) STRICT, WITHOUT ROWID;

-- ===================================================================== agents, tools, proxy, plugins (07)
CREATE TABLE agent_clients (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'agt_*' AND length(id) = 30),
  slug         TEXT    NOT NULL UNIQUE,
  display_name TEXT    NOT NULL,
  vendor       TEXT    NULL,
  kind         TEXT    NOT NULL CHECK (kind IN ('mcp','hook','proxy','plugin','cli','app','extension')),
  locality     TEXT    NOT NULL DEFAULT 'unknown' CHECK (locality IN ('cloud','local','unknown')),
  fingerprint  TEXT    NULL,
  approval     TEXT    NOT NULL DEFAULT 'unknown' CHECK (approval IN ('unknown','pending','approved','denied','revoked')),
  approved_at  INTEGER NULL,
  ui_control   INTEGER NOT NULL DEFAULT 0 CHECK (ui_control IN (0,1)),
  admin        INTEGER NOT NULL DEFAULT 0 CHECK (admin IN (0,1)),
  outbound     INTEGER NOT NULL DEFAULT 0 CHECK (outbound IN (0,1)),
  text_mode    TEXT    NOT NULL DEFAULT 'compact',
  first_seen   INTEGER NOT NULL,
  last_seen    INTEGER NULL,
  last_read_at INTEGER NULL
) STRICT;

CREATE TABLE agent_space_permissions (             -- 06 agent_grants merged (D-004)
  client_id TEXT NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  space_key TEXT NOT NULL,                           -- '' = Unsorted, else spc_…
  access    TEXT NOT NULL CHECK (access IN ('none','read','write')),
  PRIMARY KEY (client_id, space_key)
) STRICT, WITHOUT ROWID;

CREATE TABLE agent_tokens (                        -- 06 client_tokens merged (D-004)
  id             INTEGER PRIMARY KEY,
  client_id      TEXT    NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  client_kind    TEXT    NOT NULL CHECK (client_kind IN ('mcp_http','mcp_stdio','proxy','extension','hook','cli','app')),
  label          TEXT    NOT NULL,
  token_hash     BLOB    NOT NULL UNIQUE CHECK (length(token_hash) = 32),
  is_local_model INTEGER NOT NULL DEFAULT 0 CHECK (is_local_model IN (0,1)),
  created_at     INTEGER NOT NULL,
  last_used_at   INTEGER NULL,
  expires_at     INTEGER NULL,
  revoked_at     INTEGER NULL
) STRICT;

CREATE TABLE agent_approvals (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'apv_*' AND length(id) = 30),
  client_id    TEXT    NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  tool         TEXT    NULL,
  spaces       TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(spaces)),
  service_label TEXT   NULL,
  approved_via TEXT    NULL,                         -- 'touch_id','password'
  requested_at INTEGER NOT NULL,
  expires_at   INTEGER NOT NULL,
  decision     TEXT    NULL CHECK (decision IN ('allow','not_now','never','expired')),
  decided_at   INTEGER NULL
) STRICT;

CREATE TABLE confirmations (
  id          INTEGER PRIMARY KEY,
  client_id   TEXT    NULL REFERENCES agent_clients(id) ON DELETE SET NULL,
  tool        TEXT    NOT NULL,
  input_hash  BLOB    NOT NULL,
  estimate    TEXT    NOT NULL CHECK (json_valid(estimate)),
  policy      TEXT    NOT NULL CHECK (policy IN ('human','agent')),
  status      TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected','expired','used')),
  created_at  INTEGER NOT NULL,
  decided_at  INTEGER NULL,
  expires_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE tool_calls (                          -- audit without content, input hash only
  id          INTEGER PRIMARY KEY,
  client_id   TEXT    NULL REFERENCES agent_clients(id) ON DELETE SET NULL,
  surface     TEXT    NOT NULL CHECK (surface IN ('mcp','api','cli','hook','proxy','app','plugin')),
  tool        TEXT    NOT NULL,
  input_hash  BLOB    NULL,
  status      TEXT    NOT NULL,
  error_code  TEXT    NULL,
  latency_ms  INTEGER NULL,
  recall_id   TEXT    NULL,
  created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_tool_calls_client ON tool_calls(client_id, created_at);

CREATE TABLE config_installs (
  id           INTEGER PRIMARY KEY,
  client_slug  TEXT    NOT NULL,
  kind         TEXT    NOT NULL CHECK (kind IN ('mcp','hooks','plugin','extension')),
  target_path  TEXT    NOT NULL,
  block_hash   BLOB    NOT NULL,
  backup_path  TEXT    NULL,
  installed_at INTEGER NOT NULL,
  removed_at   INTEGER NULL
) STRICT;

CREATE TABLE proxy_apps (
  id            INTEGER PRIMARY KEY,
  slug          TEXT    NOT NULL UNIQUE,
  name          TEXT    NOT NULL,
  key_hash      BLOB    NOT NULL,
  upstream_kind TEXT    NOT NULL CHECK (upstream_kind IN ('anthropic','openai','openai_compatible')),
  upstream_base TEXT    NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  inject        INTEGER NOT NULL DEFAULT 1 CHECK (inject IN (0,1)),
  store         INTEGER NOT NULL DEFAULT 1 CHECK (store IN (0,1)),
  automated     INTEGER NOT NULL DEFAULT 0 CHECK (automated IN (0,1)),
  budget_tokens INTEGER NOT NULL DEFAULT 1500,
  client_id     TEXT    NULL REFERENCES agent_clients(id) ON DELETE SET NULL,
  created_at    INTEGER NOT NULL
) STRICT;

CREATE TABLE proxy_stats (
  app_id          INTEGER NOT NULL REFERENCES proxy_apps(id) ON DELETE CASCADE,
  day             TEXT    NOT NULL,
  requests        INTEGER NOT NULL DEFAULT 0,
  injected        INTEGER NOT NULL DEFAULT 0,
  skipped         TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(skipped)),
  tokens_injected INTEGER NOT NULL DEFAULT 0,
  recall_p50_ms   INTEGER NULL,
  recall_p95_ms   INTEGER NULL,
  upstream_errors INTEGER NOT NULL DEFAULT 0,
  records_stored  INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (app_id, day)
) STRICT, WITHOUT ROWID;

CREATE TABLE plugins (                             -- 02 + 07 definitions merged (D-004)
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'plg_*' AND length(id) = 30),
  plugin_key   TEXT    NOT NULL UNIQUE,              -- 'readwise-sync'
  name         TEXT    NOT NULL,
  version      TEXT    NOT NULL,
  manifest_json TEXT   NOT NULL CHECK (json_valid(manifest_json)),
  granted_json TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(granted_json)),
  spaces       TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(spaces)),
  files_hash   BLOB    NOT NULL,
  path         TEXT    NOT NULL,
  enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  installed_at INTEGER NOT NULL,
  granted_at   INTEGER NULL
) STRICT;

CREATE TABLE plugin_state (                        -- 03 name; 02 plugin_storage merged
  plugin_id TEXT NOT NULL REFERENCES plugins(id) ON DELETE CASCADE,
  key       TEXT NOT NULL,
  value     TEXT NULL CHECK (value IS NULL OR json_valid(value)),
  PRIMARY KEY (plugin_id, key)
) STRICT, WITHOUT ROWID;

CREATE TABLE ext_pairings (
  id           INTEGER PRIMARY KEY,
  extension_id TEXT    NOT NULL,
  token_hash   BLOB    NOT NULL UNIQUE,
  paired_at    INTEGER NOT NULL,
  revoked_at   INTEGER NULL
) STRICT;
