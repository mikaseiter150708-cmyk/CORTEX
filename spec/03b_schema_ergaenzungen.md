# 03b – Schema-Ergänzungen (gesammelt)

Automatisch aus den Abschnitten „Schema-Ergänzungen“ aller Spec-Dateien gesammelt. 
Vor dem Bau gegen `03_datenmodell.md` abgleichen (Phase 0): Doppelte Tabellen/Felder zusammenführen, 
Namenskonflikte nach `03_datenmodell.md` entscheiden und in `docs/DECISIONS.md` festhalten, 
dann als Migrationen anlegen.


## Aus `02_superset_funktionen.md`

```sql
-- Canvas boards (file is the truth for positions; index for search/links)
CREATE TABLE canvases(id TEXT PRIMARY KEY, name TEXT NOT NULL, file_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL, created_by TEXT NOT NULL CHECK(created_by IN ('ai','user')));
CREATE TABLE canvas_cards(canvas_id TEXT NOT NULL REFERENCES canvases(id) ON DELETE CASCADE, node_id TEXT NOT NULL,
  ref_type TEXT, ref_id TEXT, PRIMARY KEY(canvas_id, node_id));
-- Types and collections
CREATE TABLE entity_types(id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, icon TEXT, color TEXT,
  is_builtin INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE entity_type_fields(id TEXT PRIMARY KEY, type_id TEXT NOT NULL REFERENCES entity_types(id),
  key TEXT NOT NULL, label TEXT NOT NULL, field_type TEXT NOT NULL, options JSON, required INTEGER NOT NULL DEFAULT 0,
  sort INTEGER NOT NULL, sensitive INTEGER NOT NULL DEFAULT 0, UNIQUE(type_id, key));
CREATE TABLE entity_field_values(id TEXT PRIMARY KEY, entity_id TEXT NOT NULL, field_id TEXT NOT NULL,
  value JSON NOT NULL, source TEXT NOT NULL CHECK(source IN ('user','ai','import')), confidence REAL,
  status TEXT NOT NULL CHECK(status IN ('suggested','accepted','rejected')),
  valid_from TEXT, valid_to TEXT, recorded_at TEXT NOT NULL);
CREATE TABLE collections(id TEXT PRIMARY KEY, name TEXT NOT NULL, query TEXT NOT NULL, views JSON NOT NULL, created_at TEXT NOT NULL);
-- Outliner (not "blocks": that name is the daily ledger blocks)
CREATE TABLE note_blocks(id TEXT PRIMARY KEY, note_id TEXT NOT NULL REFERENCES notes(id), parent_id TEXT,
  sort INTEGER NOT NULL, record_id TEXT, last_seq INTEGER, collapsed INTEGER NOT NULL DEFAULT 0);
-- Studio
CREATE TABLE studio_outputs(id TEXT PRIMARY KEY, format TEXT NOT NULL, selection JSON NOT NULL, selection_hash TEXT NOT NULL,
  options JSON, body JSON, file_path TEXT, model TEXT, dropped_statements INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL, version INTEGER NOT NULL DEFAULT 1);
CREATE TABLE flashcards(id TEXT PRIMARY KEY, output_id TEXT REFERENCES studio_outputs(id), card_type TEXT NOT NULL,
  front TEXT NOT NULL, back TEXT NOT NULL, ease REAL NOT NULL DEFAULT 2.5, interval_days INTEGER NOT NULL DEFAULT 0,
  reps INTEGER NOT NULL DEFAULT 0, due_on TEXT, needs_review INTEGER NOT NULL DEFAULT 0);
CREATE TABLE flashcard_reviews(id TEXT PRIMARY KEY, card_id TEXT NOT NULL REFERENCES flashcards(id), grade INTEGER NOT NULL, reviewed_at TEXT NOT NULL);
CREATE TABLE quiz_attempts(id TEXT PRIMARY KEY, output_id TEXT NOT NULL, answers JSON NOT NULL, score INTEGER NOT NULL, total INTEGER NOT NULL, created_at TEXT NOT NULL);
-- Research and Reader
CREATE TABLE research_runs(id TEXT PRIMARY KEY, question TEXT NOT NULL, depth TEXT NOT NULL, sent_queries JSON NOT NULL,
  answer JSON, note_id TEXT, created_at TEXT NOT NULL);
CREATE TABLE research_web_sources(run_id TEXT NOT NULL REFERENCES research_runs(id), idx INTEGER NOT NULL, url TEXT NOT NULL,
  title TEXT, fetched_at TEXT NOT NULL, cache_path TEXT, PRIMARY KEY(run_id, idx));
CREATE TABLE reader_items(id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, url TEXT, kind TEXT NOT NULL,
  title TEXT, saved_at TEXT NOT NULL, progress REAL NOT NULL DEFAULT 0, original_path TEXT, feed_id TEXT);
CREATE TABLE reader_highlights(id TEXT PRIMARY KEY, item_id TEXT NOT NULL REFERENCES reader_items(id), record_id TEXT NOT NULL,
  start_offset INTEGER NOT NULL, end_offset INTEGER NOT NULL, ledger_seq INTEGER NOT NULL, strength REAL NOT NULL DEFAULT 1,
  last_shown_at TEXT, created_at TEXT NOT NULL);
-- Meetings, tasks, calendar, journal
CREATE TABLE meetings(id TEXT PRIMARY KEY, entity_id TEXT, calendar_event_id TEXT, started_at TEXT NOT NULL, ended_at TEXT,
  consent_confirmed INTEGER NOT NULL, audio_sha256 TEXT, audio_path TEXT, audio_delete_after TEXT, summary_note_id TEXT);
CREATE TABLE meeting_speakers(meeting_id TEXT NOT NULL, label TEXT NOT NULL, entity_id TEXT, is_self INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(meeting_id, label));
CREATE TABLE tasks(id TEXT PRIMARY KEY, title TEXT NOT NULL, notes TEXT, due_date TEXT, due_time TEXT, remind_at TEXT,
  recurrence TEXT, status TEXT NOT NULL CHECK(status IN ('open','done','dropped')), pinned_today INTEGER NOT NULL DEFAULT 0,
  project_id TEXT, origin_record_id TEXT, created_by TEXT NOT NULL, created_at TEXT NOT NULL, done_seq INTEGER);
CREATE TABLE calendar_events(id TEXT PRIMARY KEY, external_id TEXT NOT NULL UNIQUE, calendar TEXT, title TEXT,
  starts_at TEXT NOT NULL, ends_at TEXT NOT NULL, location TEXT, attendee_count INTEGER, attendees_local JSON);
CREATE TABLE journal_days(day TEXT PRIMARY KEY, mood TEXT CHECK(mood IN ('low','flat','okay','good','great')),
  place TEXT, photo_refs JSON);
-- Screen Memory (not part of the record)
CREATE TABLE screen_captures(id TEXT PRIMARY KEY, captured_at TEXT NOT NULL, app_bundle TEXT, window_title TEXT,
  text TEXT NOT NULL, delete_after TEXT NOT NULL, kept_record_id TEXT);
-- Publish
CREATE TABLE published_sites(id TEXT PRIMARY KEY, name TEXT NOT NULL, out_dir TEXT NOT NULL, options JSON, last_published_at TEXT);
CREATE TABLE published_pages(site_id TEXT NOT NULL, note_id TEXT NOT NULL, content_hash TEXT NOT NULL, record_id TEXT,
  version INTEGER NOT NULL, published_at TEXT NOT NULL, PRIMARY KEY(site_id, note_id, version));
-- Sync (own device chain stays in ledger_entries; other devices' chains here, append-only like ledger_entries)
CREATE TABLE sync_devices(device_id TEXT PRIMARY KEY, name TEXT NOT NULL, sign_pubkey BLOB NOT NULL, added_at TEXT NOT NULL,
  removed_at TEXT, is_self INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL);
CREATE TABLE sync_ledger_entries(device_id TEXT NOT NULL, seq INTEGER NOT NULL, entry_id TEXT, record_id TEXT, op TEXT NOT NULL,
  refers_to_seq INTEGER, author TEXT NOT NULL, reaction TEXT, content_hash TEXT NOT NULL, salt BLOB, sealed_at TEXT NOT NULL,
  claimed_at TEXT, prev_hash TEXT NOT NULL, entry_hash TEXT NOT NULL, PRIMARY KEY(device_id, seq));
CREATE TABLE sync_blocks(device_id TEXT NOT NULL, day TEXT NOT NULL, first_seq INTEGER, last_seq INTEGER, merkle_root TEXT,
  block_salt BLOB, fingerprint TEXT, status TEXT NOT NULL, PRIMARY KEY(device_id, day));
CREATE TABLE sync_state(device_id TEXT PRIMARY KEY, last_segment TEXT, last_seq INTEGER, last_applied_at TEXT);
ALTER TABLE records ADD COLUMN origin_device_id TEXT;
-- append-only triggers for sync_ledger_entries and sync_blocks identical to ledger_entries/blocks
-- Plugins
CREATE TABLE plugins(id TEXT PRIMARY KEY, version TEXT NOT NULL, manifest JSON NOT NULL, state TEXT NOT NULL
  CHECK(state IN ('installed','enabled','disabled')), granted_at TEXT, path TEXT NOT NULL);
CREATE TABLE plugin_storage(plugin_id TEXT NOT NULL, key TEXT NOT NULL, value JSON, PRIMARY KEY(plugin_id, key));
```

---


## Aus `04_import.md`

Migration `004_ingest.sql`. Spalten, die der Phase-1-Code bereits angelegt hat (`records.external_id`, `records.author`, `records.reaction`, `records.truncated`, `records.ledger_seq`, `conversations.not_mine`, `sources.excluded`, Tabellen `ingest_cursors`, `redactions`), werden **nicht** erneut angelegt; die Migration prüft vorher mit `pragma_table_info`.

```sql
-- jobs: queue state
ALTER TABLE jobs ADD COLUMN checkpoint TEXT NOT NULL DEFAULT '{}';
ALTER TABLE jobs ADD COLUMN progress_detail TEXT NOT NULL DEFAULT '{}';
ALTER TABLE jobs ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN max_attempts INTEGER NOT NULL DEFAULT 6;
ALTER TABLE jobs ADD COLUMN next_run_at TEXT;
ALTER TABLE jobs ADD COLUMN lease_owner TEXT;
ALTER TABLE jobs ADD COLUMN lease_until TEXT;
ALTER TABLE jobs ADD COLUMN error_kind TEXT CHECK(error_kind IN ('transient','permanent','needs_user'));
ALTER TABLE jobs ADD COLUMN error_code TEXT;
ALTER TABLE jobs ADD COLUMN dedupe_key TEXT;
ALTER TABLE jobs ADD COLUMN parent_job_id INTEGER REFERENCES jobs(id);
ALTER TABLE jobs ADD COLUMN source_id INTEGER REFERENCES sources(id);
CREATE UNIQUE INDEX jobs_dedupe_active ON jobs(dedupe_key)
  WHERE dedupe_key IS NOT NULL AND status NOT IN ('done','failed','cancelled');
CREATE INDEX jobs_pick ON jobs(status, priority DESC, created_at);

-- sources: hub state
ALTER TABLE sources ADD COLUMN status TEXT NOT NULL DEFAULT 'discovered'
  CHECK(status IN ('discovered','awaiting_authorship','needs_identity','needs_permission','not_readable','later',
                   'kept_out','queued','importing','paused','watching','up_to_date','partial','error',
                   'export_requested','request_expired','missing','removed'));
ALTER TABLE sources ADD COLUMN discovered_at TEXT;
ALTER TABLE sources ADD COLUMN last_scan_at TEXT;
ALTER TABLE sources ADD COLUMN later_until TEXT;
ALTER TABLE sources ADD COLUMN authorship_default TEXT CHECK(authorship_default IN ('mine','mixed','someone_else'));
ALTER TABLE sources ADD COLUMN self_identity TEXT NOT NULL DEFAULT '{}';     -- {"slack_user_id":"U0…"} etc.
ALTER TABLE sources ADD COLUMN parser_version INTEGER;
ALTER TABLE sources ADD COLUMN stats TEXT NOT NULL DEFAULT '{}';             -- added, skipped, excluded, unknown_types, warnings
ALTER TABLE sources ADD COLUMN last_error_code TEXT;

-- ingest_cursors: file identity for rename/rewrite detection
ALTER TABLE ingest_cursors ADD COLUMN inode INTEGER;
ALTER TABLE ingest_cursors ADD COLUMN sha256 TEXT;                           -- whole-file sources
ALTER TABLE ingest_cursors ADD COLUMN last_imported_at TEXT;

-- records: derived ingestion columns (sealed words stay locked by records_words_immutable)
ALTER TABLE records ADD COLUMN text_fp BLOB;                                 -- 16-byte content fingerprint
ALTER TABLE records ADD COLUMN verified INTEGER NOT NULL DEFAULT 0;
ALTER TABLE records ADD COLUMN capture_mode TEXT NOT NULL DEFAULT 'import' CHECK(capture_mode IN ('live','import'));
ALTER TABLE records ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;            -- not mine / hide rule
ALTER TABLE records ADD COLUMN ai_excluded INTEGER NOT NULL DEFAULT 0;       -- seal-only rule
ALTER TABLE records ADD COLUMN version_of INTEGER REFERENCES records(id);
ALTER TABLE records ADD COLUMN is_current INTEGER NOT NULL DEFAULT 1;
ALTER TABLE records ADD COLUMN branch TEXT NOT NULL DEFAULT 'active' CHECK(branch IN ('active','inactive'));
ALTER TABLE records ADD COLUMN reaction_conf REAL;
ALTER TABLE records ADD COLUMN reaction_by TEXT CHECK(reaction_by IN ('source','rules','ai','user'));
ALTER TABLE records ADD COLUMN author_override TEXT CHECK(author_override IN ('human','machine','quoted'));
ALTER TABLE records ADD COLUMN lang TEXT;
CREATE INDEX records_text_fp ON records(conversation_id, text_fp);
CREATE INDEX records_hidden ON records(hidden) WHERE hidden = 1;
CREATE INDEX records_ext ON records(source_id, external_id);

-- conversations
ALTER TABLE conversations ADD COLUMN fp BLOB;
ALTER TABLE conversations ADD COLUMN url TEXT;
CREATE INDEX conversations_fp ON conversations(fp);

CREATE TABLE conversation_versions(
  id INTEGER PRIMARY KEY,
  conversation_id INTEGER NOT NULL REFERENCES conversations(id),
  job_id INTEGER REFERENCES jobs(id),
  title TEXT, message_count INTEGER NOT NULL, fp BLOB, seen_at TEXT NOT NULL
);

-- same content seen again from another source/export
CREATE TABLE record_aliases(
  record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  source_id INTEGER NOT NULL REFERENCES sources(id),
  external_id TEXT NOT NULL,
  seen_at TEXT NOT NULL,
  PRIMARY KEY(source_id, external_id)
);

-- passages with a different author inside one record
CREATE TABLE authorship_spans(
  id INTEGER PRIMARY KEY,
  record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  start INTEGER NOT NULL, "end" INTEGER NOT NULL,
  author TEXT NOT NULL CHECK(author IN ('human','machine','quoted')),
  reason TEXT NOT NULL,
  created_by TEXT NOT NULL DEFAULT 'rules' CHECK(created_by IN ('rules','ai','user')),
  created_at TEXT NOT NULL
);
CREATE INDEX authorship_spans_record ON authorship_spans(record_id);

-- chunks: positions and embedding state
ALTER TABLE chunks ADD COLUMN start_char INTEGER;
ALTER TABLE chunks ADD COLUMN end_char INTEGER;
ALTER TABLE chunks ADD COLUMN embed_status TEXT NOT NULL DEFAULT 'pending'
  CHECK(embed_status IN ('pending','done','skipped_short','skipped_machine','blocked','failed'));
CREATE INDEX chunks_embed ON chunks(embed_status) WHERE embed_status = 'pending';
ALTER TABLE embeddings ADD COLUMN quant TEXT NOT NULL DEFAULT 'f32' CHECK(quant IN ('f32','int8'));

-- redaction details and allowlist
ALTER TABLE redactions ADD COLUMN masked TEXT;
ALTER TABLE redactions ADD COLUMN start INTEGER;
ALTER TABLE redactions ADD COLUMN "end" INTEGER;
ALTER TABLE redactions ADD COLUMN rule_id TEXT;
ALTER TABLE redactions ADD COLUMN decided_at TEXT;
ALTER TABLE redactions ADD COLUMN post_scan INTEGER NOT NULL DEFAULT 0;      -- found by "Scan existing entries"
CREATE TABLE redaction_allowlist(value_sha256 BLOB PRIMARY KEY, type TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE redaction_rules(                                                  -- user-defined rules
  id TEXT PRIMARY KEY, type TEXT NOT NULL, pattern TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
  builtin INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL
);

-- exclusion rules
CREATE TABLE exclusion_rules(
  id INTEGER PRIMARY KEY,
  rule_text TEXT NOT NULL,
  parsed TEXT NOT NULL,                       -- JSON AST
  action TEXT NOT NULL CHECK(action IN ('keep-out','hide','seal-only')),
  enabled INTEGER NOT NULL DEFAULT 1,
  hits INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  created_by TEXT NOT NULL CHECK(created_by IN ('user','ai','system')),
  ledger_seq INTEGER
);

-- Record Live gaps
CREATE TABLE live_gaps(
  id INTEGER PRIMARY KEY,
  started_at TEXT NOT NULL, ended_at TEXT,
  reason TEXT NOT NULL CHECK(reason IN ('user','service_down','low_disk')),
  start_seq INTEGER, end_seq INTEGER
);

-- Request an export
CREATE TABLE export_requests(
  id INTEGER PRIMARY KEY,
  service TEXT NOT NULL,
  requested_at TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('waiting','matched','expired','cancelled')),
  matched_path TEXT, matched_at TEXT,
  job_id INTEGER REFERENCES jobs(id)
);
CREATE TABLE seen_downloads(fingerprint BLOB PRIMARY KEY, path TEXT NOT NULL, kind TEXT, seen_at TEXT NOT NULL);

-- attachments (images, audio, original files), content-addressed
CREATE TABLE attachments(
  id INTEGER PRIMARY KEY,
  record_id INTEGER REFERENCES records(id) ON DELETE SET NULL,
  conversation_id INTEGER REFERENCES conversations(id),
  kind TEXT NOT NULL CHECK(kind IN ('image','audio','pdf','html','file')),
  sha256 TEXT NOT NULL,
  stored_path TEXT,                          -- under <CORTEX_HOME>/attachments, NULL if linked only
  original_path TEXT,
  mime TEXT, bytes INTEGER,
  ledger_seq INTEGER,                         -- audio sealed before transcription (§15.25)
  meta TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL
);
CREATE INDEX attachments_sha ON attachments(sha256);
CREATE INDEX attachments_record ON attachments(record_id);
```

Settings-Schlüssel (in `settings`, kein Schema): `record_live`, `heartbeat`, `jobs.paused`, `watch_downloads`, `import_thinking`, `embed_machine_output`, `embedding_storage`, `project_containers`, `identity_names`, `estimate_factors`, `redaction.entropy_threshold`, `ocr.languages`, `whisper.model`.

---


## Aus `05_gedaechtnis_recall.md`

Ergänzungen zu §3 der Grundlage (SQLite/SQLCipher). Wo `03_datenmodell.md` dieselbe Tabelle definiert, gilt dort, mit mindestens diesen Spalten.

```sql
-- Läufe und Kosten -----------------------------------------------------------
CREATE TABLE derivation_runs (
  id TEXT PRIMARY KEY, step TEXT NOT NULL, agent TEXT NOT NULL,
  mode TEXT NOT NULL CHECK (mode IN ('api','local','no_ai')),
  provider TEXT, model TEXT, prompt_version TEXT, schema_version TEXT,
  started_at TEXT NOT NULL, finished_at TEXT, input_count INTEGER DEFAULT 0,
  tokens_in INTEGER DEFAULT 0, tokens_cached INTEGER DEFAULT 0, tokens_out INTEGER DEFAULT 0,
  cost_usd REAL DEFAULT 0, status TEXT NOT NULL DEFAULT 'running', error TEXT);

CREATE TABLE ai_accounts (
  id TEXT PRIMARY KEY, provider TEXT NOT NULL,
  billing TEXT NOT NULL CHECK (billing IN ('metered','quota','free_local')),
  monthly_cap REAL, currency TEXT DEFAULT 'USD', quota_window_hours INTEGER DEFAULT 5,
  quota_tokens INTEGER, quota_share REAL DEFAULT 0.30, max_busy_minutes_per_day INTEGER DEFAULT 240,
  paused_until TEXT, created_at TEXT NOT NULL);          -- Keys selbst nur im Schlüsselbund

CREATE TABLE ai_usage (
  id INTEGER PRIMARY KEY, account_id TEXT NOT NULL REFERENCES ai_accounts(id),
  run_id TEXT REFERENCES derivation_runs(id), job_id TEXT, purpose TEXT NOT NULL,
  model TEXT NOT NULL, tokens_in INTEGER, tokens_cached INTEGER, tokens_cache_write INTEGER,
  tokens_out INTEGER, batch_api INTEGER DEFAULT 0, cost_usd REAL NOT NULL, created_at TEXT NOT NULL);
CREATE INDEX ai_usage_month ON ai_usage(account_id, created_at);

CREATE TABLE run_estimates (
  id TEXT PRIMARY KEY, scope JSON NOT NULL, steps JSON NOT NULL,
  tokens_in INTEGER, tokens_out INTEGER, cost_low REAL, cost_high REAL,
  duration_s INTEGER, batch_option JSON, status TEXT CHECK (status IN ('pending','approved','declined','expired')),
  created_at TEXT NOT NULL, decided_at TEXT);

CREATE TABLE llm_cache (key TEXT PRIMARY KEY, step TEXT, model TEXT, response_json TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE llm_cache_inputs (key TEXT NOT NULL REFERENCES llm_cache(key) ON DELETE CASCADE,
  record_id TEXT NOT NULL, PRIMARY KEY (key, record_id));

-- Klassifikation ---------------------------------------------------------------
CREATE TABLE record_annotations (
  record_id TEXT NOT NULL REFERENCES records(id), run_id TEXT NOT NULL REFERENCES derivation_runs(id),
  kind TEXT, kind_conf REAL, space_id TEXT, space_conf REAL, project_id TEXT, project_conf REAL,
  lang TEXT, importance REAL, is_current INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL,
  PRIMARY KEY (record_id, run_id));
ALTER TABLE records ADD COLUMN importance REAL;
ALTER TABLE records ADD COLUMN lang TEXT;

-- Entitäten / Fakten ------------------------------------------------------------
ALTER TABLE entities ADD COLUMN merged_into TEXT REFERENCES entities(id);
ALTER TABLE entities ADD COLUMN description TEXT;
ALTER TABLE entities ADD COLUMN run_id TEXT;
CREATE TABLE entity_embeddings (entity_id TEXT PRIMARY KEY, model TEXT, vector BLOB);   -- sqlite-vec
CREATE TABLE entity_merges (
  id TEXT PRIMARY KEY, kept_id TEXT NOT NULL, merged_id TEXT NOT NULL, score REAL,
  method TEXT CHECK (method IN ('auto','llm','user')), created_at TEXT NOT NULL, undone_at TEXT);
CREATE TABLE entity_merge_moves (merge_id TEXT NOT NULL REFERENCES entity_merges(id),
  table_name TEXT NOT NULL, row_id TEXT NOT NULL, column_name TEXT NOT NULL, old_value TEXT NOT NULL);

ALTER TABLE facts ADD COLUMN valid_from_precision TEXT DEFAULT 'unknown';
ALTER TABLE facts ADD COLUMN negated INTEGER NOT NULL DEFAULT 0;
ALTER TABLE facts ADD COLUMN temporal_cue TEXT;
ALTER TABLE facts ADD COLUMN asserted_by TEXT;
ALTER TABLE facts ADD COLUMN superseded_at TEXT;
ALTER TABLE facts ADD COLUMN object_norm TEXT;
ALTER TABLE facts ADD COLUMN run_id TEXT;
CREATE INDEX facts_sp ON facts(subject_entity_id, predicate, status);
CREATE TABLE predicate_overrides (subject_entity_id TEXT, predicate TEXT, multi_valued INTEGER NOT NULL,
  PRIMARY KEY (subject_entity_id, predicate));

CREATE TABLE human_overrides (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL,   -- er_distinct, fact_resolution, lesson_field, note_statement_rejected, ...
  object_type TEXT, object_id TEXT, payload JSON, created_at TEXT NOT NULL);

-- Lessons -----------------------------------------------------------------------
ALTER TABLE lessons ADD COLUMN polarity TEXT NOT NULL DEFAULT 'avoid';      -- avoid | keep_doing
ALTER TABLE lessons ADD COLUMN category TEXT;                               -- behavior|style|process|technical|safety|communication
ALTER TABLE lessons ADD COLUMN scope TEXT NOT NULL DEFAULT 'global';        -- global|space|project
ALTER TABLE lessons ADD COLUMN scope_id TEXT;
ALTER TABLE lessons ADD COLUMN triggers JSON;                               -- {keywords,tools,commands,file_globs}
ALTER TABLE lessons ADD COLUMN n_corrections INTEGER NOT NULL DEFAULT 1;
ALTER TABLE lessons ADD COLUMN merged_into TEXT REFERENCES lessons(id);
ALTER TABLE lessons ADD COLUMN reviewed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lessons ADD COLUMN run_id TEXT;
CREATE TABLE lesson_embeddings (lesson_id TEXT PRIMARY KEY, model TEXT, vector BLOB);
CREATE TABLE lesson_signals (
  id INTEGER PRIMARY KEY, record_id TEXT NOT NULL, conversation_id TEXT, signal TEXT NOT NULL,
  weight REAL NOT NULL, polarity TEXT NOT NULL, detected_at TEXT NOT NULL);
CREATE TABLE correction_moments (
  id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, trigger_record_id TEXT NOT NULL,
  mistake_record_id TEXT, original_instruction_record_id TEXT, score REAL NOT NULL,
  polarity TEXT NOT NULL, strong INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL CHECK (status IN ('candidate','extracted','rejected','merged')),
  reject_reason TEXT, lesson_id TEXT REFERENCES lessons(id), run_id TEXT, created_at TEXT NOT NULL);
CREATE TABLE lesson_events (
  id INTEGER PRIMARY KEY, lesson_id TEXT NOT NULL REFERENCES lessons(id),
  kind TEXT NOT NULL CHECK (kind IN ('triggered','violated','confirmed','escalated','archived','edited')),
  recall_id TEXT, session_id TEXT, detail JSON, at TEXT NOT NULL);

-- Preferences / Decisions / Directions -----------------------------------------
ALTER TABLE preferences ADD COLUMN topic TEXT;
ALTER TABLE preferences ADD COLUMN statement_src TEXT;
ALTER TABLE preferences ADD COLUMN superseded_by TEXT;
ALTER TABLE preferences ADD COLUMN run_id TEXT;
ALTER TABLE decisions ADD COLUMN scope_id TEXT;
ALTER TABLE decisions ADD COLUMN reverses TEXT REFERENCES decisions(id);
ALTER TABLE decisions ADD COLUMN run_id TEXT;                -- status: active|revisited|reversed|superseded
ALTER TABLE directions ADD COLUMN author TEXT;               -- human|machine|joint
ALTER TABLE directions ADD COLUMN confidence REAL;
ALTER TABLE directions ADD COLUMN run_id TEXT;
ALTER TABLE dead_ends ADD COLUMN kind TEXT;                  -- failed_attempt|rejected_option|abandoned_plan|disproved_hypothesis
ALTER TABLE dead_ends ADD COLUMN direction_id TEXT REFERENCES directions(id);
ALTER TABLE dead_ends ADD COLUMN confidence REAL;
ALTER TABLE dead_ends ADD COLUMN run_id TEXT;
CREATE TABLE outcomes (
  id TEXT PRIMARY KEY, direction_id TEXT NOT NULL REFERENCES directions(id),
  result TEXT NOT NULL CHECK (result IN ('implemented','confirmed','disproved','dropped','partially')),
  summary TEXT, ledger_seq INTEGER NOT NULL, created_by TEXT NOT NULL, run_id TEXT, created_at TEXT NOT NULL);

-- Notes -------------------------------------------------------------------------
ALTER TABLE notes ADD COLUMN note_kind TEXT;               -- area_hub|project|entity|topic|user|manual|imported
ALTER TABLE notes ADD COLUMN owner TEXT NOT NULL DEFAULT 'agent';   -- agent|human
ALTER TABLE notes ADD COLUMN status_word TEXT;
ALTER TABLE notes ADD COLUMN target_type TEXT;
ALTER TABLE notes ADD COLUMN target_id TEXT;
ALTER TABLE notes ADD COLUMN rev INTEGER NOT NULL DEFAULT 1;
ALTER TABLE notes ADD COLUMN run_id TEXT;
CREATE TABLE note_statements (
  id TEXT PRIMARY KEY, note_id TEXT NOT NULL REFERENCES notes(id), section TEXT NOT NULL,
  ord INTEGER NOT NULL, text TEXT NOT NULL, revises TEXT REFERENCES note_statements(id),
  created_rev INTEGER NOT NULL, retired_at TEXT, run_id TEXT, created_at TEXT NOT NULL);
CREATE TABLE note_statement_evidence (
  statement_id TEXT NOT NULL REFERENCES note_statements(id), ord INTEGER NOT NULL,
  record_id TEXT, speaker TEXT, quote_start INTEGER, quote_end INTEGER, date TEXT,
  object_type TEXT, object_id TEXT,                         -- für object_ref-Belege
  PRIMARY KEY (statement_id, ord),
  CHECK ((record_id IS NOT NULL AND quote_start IS NOT NULL AND quote_end > quote_start) OR object_id IS NOT NULL));
CREATE TABLE note_statement_embeddings (statement_id TEXT PRIMARY KEY, model TEXT, vector BLOB);
CREATE TABLE note_revisions (
  note_id TEXT NOT NULL REFERENCES notes(id), rev INTEGER NOT NULL, body_md TEXT NOT NULL,
  ops JSON, from_records JSON, author TEXT NOT NULL, run_id TEXT, ledger_seq INTEGER, created_at TEXT NOT NULL,
  PRIMARY KEY (note_id, rev));

-- Schlaf, Brücken, Stärke --------------------------------------------------------
CREATE TABLE bridges (
  id TEXT PRIMARY KEY, a_type TEXT NOT NULL, a_id TEXT NOT NULL, c_type TEXT NOT NULL, c_id TEXT NOT NULL,
  via JSON, score REAL, judge_score INTEGER, idea TEXT,
  status TEXT NOT NULL CHECK (status IN ('candidate','shown','useful','not_useful')),
  shown_on TEXT, run_id TEXT, created_at TEXT NOT NULL, UNIQUE (a_type, a_id, c_type, c_id));
CREATE TABLE briefs (day TEXT PRIMARY KEY, payload JSON NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE memory_strength (
  object_type TEXT NOT NULL, object_id TEXT NOT NULL, s REAL NOT NULL, stability_days REAL,   -- NULL = kein Verfall
  last_event_at TEXT NOT NULL, reinforce_count INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (object_type, object_id));

-- Ordner, Tags, Inbox, Undo --------------------------------------------------------
CREATE TABLE folders (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, parent_id TEXT REFERENCES folders(id), space_id TEXT,
  created_by TEXT NOT NULL CHECK (created_by IN ('machine','user')), renamed_by_user INTEGER DEFAULT 0,
  merged_into TEXT REFERENCES folders(id), centroid BLOB, run_id TEXT, created_at TEXT NOT NULL);
CREATE TABLE folder_items (
  folder_id TEXT NOT NULL REFERENCES folders(id), object_type TEXT NOT NULL, object_id TEXT NOT NULL,
  confidence REAL, assigned_by TEXT NOT NULL, run_id TEXT, created_at TEXT NOT NULL,
  PRIMARY KEY (object_type, object_id));                    -- genau ein Hauptordner
CREATE TABLE tag_schemas (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, definition JSON NOT NULL, version INTEGER NOT NULL DEFAULT 1,
  created_by TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE tag_runs (
  id TEXT PRIMARY KEY, schema_id TEXT NOT NULL REFERENCES tag_schemas(id), schema_version INTEGER,
  scope JSON NOT NULL, model TEXT, estimate_id TEXT REFERENCES run_estimates(id),
  status TEXT NOT NULL, coverage REAL, sample_only INTEGER DEFAULT 0, started_at TEXT, finished_at TEXT);
CREATE TABLE tags (
  run_id TEXT NOT NULL REFERENCES tag_runs(id), object_type TEXT NOT NULL, object_id TEXT NOT NULL,
  label TEXT NOT NULL, confidence REAL, created_by TEXT NOT NULL DEFAULT 'machine',
  PRIMARY KEY (run_id, object_type, object_id, label));
CREATE TABLE inbox_items (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL,   -- conflict, space_unsure, entity_merge, lesson_conflict, note_update, outcome_check, folder_name, folder_merge, predicate_proposal, reprocess_summary
  object_type TEXT, object_id TEXT, payload JSON NOT NULL,
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','resolved','dismissed')),
  resolution JSON, created_at TEXT NOT NULL, resolved_at TEXT);
CREATE TABLE undo_log (
  id TEXT PRIMARY KEY, action TEXT NOT NULL, actor TEXT NOT NULL, inverse JSON NOT NULL,
  created_at TEXT NOT NULL, undone_at TEXT);

-- Recall ---------------------------------------------------------------------------
ALTER TABLE recall_log ADD COLUMN session_id TEXT;
ALTER TABLE recall_log ADD COLUMN project_id TEXT;
ALTER TABLE recall_log ADD COLUMN mode TEXT;
ALTER TABLE recall_log ADD COLUMN degraded JSON;
ALTER TABLE recall_log ADD COLUMN cache_hit INTEGER NOT NULL DEFAULT 0;
CREATE TABLE recall_items (
  recall_id TEXT NOT NULL REFERENCES recall_log(id), rank INTEGER NOT NULL, section TEXT NOT NULL,
  object_type TEXT NOT NULL, object_id TEXT NOT NULL, score REAL, tokens INTEGER,
  PRIMARY KEY (recall_id, rank));
CREATE INDEX recall_items_obj ON recall_items(object_type, object_id);

-- Evaluation -----------------------------------------------------------------------
CREATE TABLE eval_runs (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK (kind IN ('lesson_replay','recall','longmemeval','extraction')),
  config JSON NOT NULL, metrics JSON, report_path TEXT, cost_usd REAL, started_at TEXT, finished_at TEXT, status TEXT);
CREATE TABLE eval_cases (
  id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES eval_runs(id), case_key TEXT NOT NULL,
  input JSON, expected JSON, output JSON, verdict JSON, score REAL, cost_usd REAL);
CREATE TABLE recall_gold (
  id TEXT PRIMARY KEY, query TEXT NOT NULL, project_id TEXT, category TEXT NOT NULL,
  relevant JSON NOT NULL, must_include_lessons JSON, as_of TEXT, created_by TEXT NOT NULL, created_at TEXT NOT NULL);
```

`settings`-Schlüssel dieses Teils: `memory.mode`, `memory.step_models`, `memory.local_bench`, `memory.estimator`, `recall.defaults` (budget, k-Werte, Gewichte aus §18.5, Reranker an/aus), `eval.model`, `eval.judge_model`.


## Aus `06_siegel_sicherheit.md`

```sql
CREATE TABLE ledger_payloads (seq INTEGER PRIMARY KEY REFERENCES ledger_entries(seq), envelope BLOB NOT NULL);

CREATE TABLE block_stamps (
  id INTEGER PRIMARY KEY, day DATE NOT NULL REFERENCES blocks(day),
  service_type TEXT NOT NULL CHECK (service_type IN ('ots','rfc3161')), service_id TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'initial' CHECK (kind IN ('initial','renewal','resubmit')),
  renews_stamp_id INTEGER REFERENCES block_stamps(id),
  request_digest BLOB NOT NULL, nonce BLOB, token BLOB,
  status TEXT NOT NULL CHECK (status IN ('requested','pending','confirmed','failed','superseded')),
  submitted_at INTEGER, confirmed_at INTEGER, attested_time INTEGER,
  bitcoin_height INTEGER, bitcoin_block_hash TEXT, bitcoin_header BLOB,
  tsa_chain_pem TEXT, revocation_info BLOB,
  attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at INTEGER, last_error TEXT);

CREATE TABLE ledger_verifications (id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, finished_at INTEGER,
  scope TEXT NOT NULL, result TEXT CHECK (result IN ('ok','warning','broken','error')), first_bad_seq INTEGER,
  entries_checked INTEGER, findings JSON);
CREATE TABLE ledger_verify_days (verification_id INTEGER REFERENCES ledger_verifications(id), day DATE,
  status TEXT CHECK (status IN ('ok','warning','broken','unsealed')), detail JSON, PRIMARY KEY (verification_id, day));

CREATE TABLE client_tokens (id INTEGER PRIMARY KEY,
  client_kind TEXT CHECK (client_kind IN ('mcp_http','mcp_stdio','proxy','extension','hook','cli')),
  label TEXT NOT NULL, token_sha256 BLOB NOT NULL UNIQUE, created_at INTEGER NOT NULL,
  last_used_at INTEGER, revoked_at INTEGER, expires_at INTEGER, is_local_model INTEGER NOT NULL DEFAULT 0);
CREATE TABLE agent_grants (id INTEGER PRIMARY KEY, client_token_id INTEGER NOT NULL REFERENCES client_tokens(id),
  state TEXT NOT NULL CHECK (state IN ('pending_approval','approved','denied','revoked')),
  space_id INTEGER REFERENCES spaces(id), permission TEXT CHECK (permission IN ('none','read','write')),
  approved_at INTEGER, approved_via TEXT, service_label TEXT);

CREATE TABLE egress_routes (route TEXT PRIMARY KEY, enabled INTEGER NOT NULL DEFAULT 0, enabled_at INTEGER, config JSON);
CREATE TABLE egress_log (id INTEGER PRIMARY KEY, route TEXT NOT NULL, destination_host TEXT, client_token_id INTEGER,
  bytes INTEGER, segments INTEGER, withheld INTEGER, outcome TEXT CHECK (outcome IN ('sent','blocked','failed')), created_at INTEGER NOT NULL);
CREATE TABLE sealed_markers (object_type TEXT NOT NULL, object_id TEXT NOT NULL,
  category TEXT CHECK (category IN ('health','other_person','user_sealed')), source TEXT CHECK (source IN ('auto','user','inherited')),
  created_at INTEGER NOT NULL, PRIMARY KEY (object_type, object_id, category));
CREATE TABLE sealed_shingles (h INTEGER PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE blob_keys (blob_id TEXT PRIMARY KEY, key BLOB NOT NULL);
CREATE TABLE forget_operations (id INTEGER PRIMARY KEY, requested_at INTEGER, executed_at INTEGER, scope JSON, counts JSON,
  status TEXT CHECK (status IN ('planned','done','failed')));

-- Schreibschutz (Auszug, vollständig wie §1.11)
CREATE TRIGGER ledger_no_delete BEFORE DELETE ON ledger_entries BEGIN SELECT RAISE(ABORT,'ledger is append-only'); END;
CREATE TRIGGER ledger_update_only_forget BEFORE UPDATE ON ledger_entries
WHEN NOT (NEW.salt IS NULL AND OLD.salt IS NOT NULL
  AND NEW.seq IS OLD.seq AND NEW.entry_id IS OLD.entry_id AND NEW.record_id IS OLD.record_id AND NEW.op IS OLD.op
  AND NEW.refers_to_seq IS OLD.refers_to_seq AND NEW.author IS OLD.author AND NEW.reaction IS OLD.reaction
  AND NEW.content_hash IS OLD.content_hash AND NEW.sealed_at IS OLD.sealed_at AND NEW.claimed_at IS OLD.claimed_at
  AND NEW.prev_hash IS OLD.prev_hash AND NEW.entry_hash IS OLD.entry_hash
  AND EXISTS (SELECT 1 FROM ledger_entries t WHERE t.op='tombstone' AND t.refers_to_seq=OLD.seq))
BEGIN SELECT RAISE(ABORT,'ledger: illegal update'); END;
CREATE TRIGGER payload_no_update BEFORE UPDATE ON ledger_payloads BEGIN SELECT RAISE(ABORT,'payload immutable'); END;
CREATE TRIGGER payload_delete_only_forget BEFORE DELETE ON ledger_payloads
WHEN NOT EXISTS (SELECT 1 FROM ledger_entries t WHERE t.op='tombstone' AND t.refers_to_seq=OLD.seq)
BEGIN SELECT RAISE(ABORT,'payload: delete needs forget tombstone'); END;
CREATE TRIGGER blocks_no_delete BEFORE DELETE ON blocks BEGIN SELECT RAISE(ABORT,'blocks are append-only'); END;
CREATE TRIGGER blocks_transitions BEFORE UPDATE ON blocks
WHEN NOT (NEW.day IS OLD.day AND NEW.first_seq IS OLD.first_seq AND (
   (OLD.status='open' AND NEW.status='sealed' AND OLD.merkle_root IS NULL AND NEW.merkle_root IS NOT NULL
    AND NEW.fingerprint IS NOT NULL AND NEW.block_salt IS NOT NULL AND NEW.last_seq IS NOT NULL
    AND NEW.timestamp_token IS NULL)
OR (OLD.status='sealed' AND NEW.status='stamped' AND NEW.last_seq IS OLD.last_seq AND NEW.merkle_root IS OLD.merkle_root
    AND NEW.block_salt IS OLD.block_salt AND NEW.fingerprint IS OLD.fingerprint
    AND OLD.timestamp_token IS NULL AND NEW.timestamp_token IS NOT NULL AND NEW.timestamped_at IS NOT NULL)))
BEGIN SELECT RAISE(ABORT,'blocks: illegal transition'); END;
```
Hinweis: Die Tombstone-Bedingung im Trigger prüft nur „Tombstone existiert“; den Grund `forget` prüft der Rust-Code und Verify V8 (der Grund steckt im Envelope). Settings-Schlüssel: `ledger.timezone`, `stamping.enabled`, `stamping.services`, `stamping.cover_traffic`, `security.lock_mode` (`standard|strict`), `security.idle_lock_minutes`, `security.agents_read_while_locked`.


## Aus `07_mcp_cli_proxy_technik.md`

```sql
-- Agenten (MCP-Clients, Hooks, Proxy-Apps, Plugins, CLI)
CREATE TABLE agent_clients(
  id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, vendor TEXT,
  kind TEXT NOT NULL CHECK(kind IN ('mcp','hook','proxy','plugin','cli','app')),
  locality TEXT NOT NULL DEFAULT 'unknown' CHECK(locality IN ('cloud','local','unknown')),
  fingerprint TEXT, approval TEXT NOT NULL DEFAULT 'unknown' CHECK(approval IN ('unknown','pending','approved','denied','revoked')),
  approved_at TEXT, ui_control INTEGER NOT NULL DEFAULT 0, admin INTEGER NOT NULL DEFAULT 0,
  outbound INTEGER NOT NULL DEFAULT 0, text_mode TEXT NOT NULL DEFAULT 'compact',
  first_seen TEXT NOT NULL, last_seen TEXT, last_read_at TEXT);
CREATE TABLE agent_space_permissions(
  client_id INTEGER NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
  access TEXT NOT NULL CHECK(access IN ('read','write','none')), PRIMARY KEY(client_id, space_id));
CREATE TABLE agent_tokens(
  id INTEGER PRIMARY KEY, client_id INTEGER NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE, created_at TEXT NOT NULL, last_used_at TEXT, revoked_at TEXT);
CREATE TABLE agent_approvals(
  id INTEGER PRIMARY KEY, client_id INTEGER NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  tool TEXT, requested_at TEXT NOT NULL, expires_at TEXT NOT NULL,
  decision TEXT CHECK(decision IN ('allow','not_now','never','expired')), decided_at TEXT, spaces TEXT);
-- Bestätigungen (§2.5) und Undo (§2.8.6)
CREATE TABLE confirmations(
  id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES agent_clients(id), tool TEXT NOT NULL,
  input_hash TEXT NOT NULL, estimate TEXT NOT NULL, policy TEXT NOT NULL CHECK(policy IN ('human','agent')),
  status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','approved','rejected','expired','used')),
  created_at TEXT NOT NULL, decided_at TEXT, expires_at TEXT NOT NULL);
CREATE TABLE undo_actions(
  id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES agent_clients(id), tool TEXT NOT NULL,
  inverse TEXT NOT NULL, ledger_seq INTEGER, created_at TEXT NOT NULL, undoable_until TEXT, undone_at TEXT);
-- Audit aller Tool-Aufrufe (ohne Inhalte, nur Hash des Inputs)
CREATE TABLE tool_calls(
  id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES agent_clients(id),
  surface TEXT NOT NULL CHECK(surface IN ('mcp','api','cli','hook','proxy','app','plugin')),
  tool TEXT NOT NULL, input_hash TEXT, status TEXT NOT NULL, error_code TEXT,
  latency_ms INTEGER, recall_id INTEGER, created_at TEXT NOT NULL);
CREATE INDEX tool_calls_client_time ON tool_calls(client_id, created_at);
-- Fremde Configs, die CORTEX geändert hat (§2.12, §3.8)
CREATE TABLE config_installs(
  id INTEGER PRIMARY KEY, client_slug TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('mcp','hooks','plugin','extension')),
  target_path TEXT NOT NULL, block_hash TEXT NOT NULL, backup_path TEXT, installed_at TEXT NOT NULL, removed_at TEXT);
-- Memory-Proxy (§6)
CREATE TABLE proxy_apps(
  id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL, key_hash TEXT NOT NULL,
  upstream_kind TEXT NOT NULL CHECK(upstream_kind IN ('anthropic','openai','openai_compatible')),
  upstream_base TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, inject INTEGER NOT NULL DEFAULT 1,
  store INTEGER NOT NULL DEFAULT 1, automated INTEGER NOT NULL DEFAULT 0, budget_tokens INTEGER NOT NULL DEFAULT 1500,
  client_id INTEGER REFERENCES agent_clients(id), created_at TEXT NOT NULL);
CREATE TABLE proxy_stats(
  app_id INTEGER NOT NULL REFERENCES proxy_apps(id) ON DELETE CASCADE, day TEXT NOT NULL,
  requests INTEGER NOT NULL DEFAULT 0, injected INTEGER NOT NULL DEFAULT 0, skipped TEXT NOT NULL DEFAULT '{}',
  tokens_injected INTEGER NOT NULL DEFAULT 0, recall_p50_ms INTEGER, recall_p95_ms INTEGER,
  upstream_errors INTEGER NOT NULL DEFAULT 0, records_stored INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(app_id, day));
-- Plugins (§8.8) und Browser-Erweiterung (§7)
CREATE TABLE plugins(
  id INTEGER PRIMARY KEY, plugin_id TEXT NOT NULL UNIQUE, name TEXT NOT NULL, version TEXT NOT NULL,
  files_hash TEXT NOT NULL, permissions TEXT NOT NULL, spaces TEXT NOT NULL DEFAULT '[]',
  enabled INTEGER NOT NULL DEFAULT 1, installed_at TEXT NOT NULL);
CREATE TABLE ext_pairings(
  id INTEGER PRIMARY KEY, extension_id TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
  paired_at TEXT NOT NULL, revoked_at TEXT);
-- Erweiterungen bestehender Tabellen
ALTER TABLE recall_log ADD COLUMN client_id INTEGER REFERENCES agent_clients(id);
ALTER TABLE recall_log ADD COLUMN surface TEXT;     -- mcp|hook|proxy|cli|api|app|plugin
ALTER TABLE recall_log ADD COLUMN tool TEXT;
ALTER TABLE recall_log ADD COLUMN session_id TEXT;  -- Claude-Code-Session bzw. MCP-Session
ALTER TABLE recall_log ADD COLUMN conv_key TEXT;    -- Proxy-Gesprächsschlüssel
ALTER TABLE records ADD COLUMN client_id INTEGER REFERENCES agent_clients(id);  -- schreibender Client; ob er in den kanonischen Inhalt eingeht, regelt 06_siegel_sicherheit.md
```

Abstimmungspunkte mit Nachbardateien: Tabellen für Ordner, Schemas, Läufe und Ausschlüsse kommen aus
`03_datenmodell.md` bzw. `04_import.md`; die Aufnahme des Client-Namens in den versiegelten Inhalt
regelt `06_siegel_sicherheit.md`.


## Aus `11_custody_marktplatz.md`

```sql
-- Teil A
CREATE TABLE key_split (
  version INTEGER PRIMARY KEY,
  scheme TEXT NOT NULL CHECK (scheme IN ('2of3','3of5')),
  created_at TEXT NOT NULL,
  revoked_at TEXT
);
CREATE TABLE key_shares (
  id TEXT PRIMARY KEY,
  split_version INTEGER NOT NULL REFERENCES key_split(version),
  holder_kind TEXT NOT NULL CHECK (holder_kind IN ('keychain','kit','trusted_person','steward','heir')),
  holder_label TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  created_at TEXT NOT NULL,
  revoked_at TEXT
);
CREATE TABLE terms_versions (
  version INTEGER PRIMARY KEY,
  terms_json TEXT NOT NULL,
  signature TEXT NOT NULL,
  created_at TEXT NOT NULL,
  ledger_seq INTEGER NOT NULL
);
CREATE TABLE receipts (
  id TEXT PRIMARY KEY,
  type TEXT NOT NULL,
  actor_kind TEXT NOT NULL,
  actor_name TEXT NOT NULL,
  purpose TEXT,
  body_json TEXT NOT NULL,
  signature TEXT NOT NULL,
  created_at TEXT NOT NULL,
  ledger_seq INTEGER
);
CREATE TABLE audit_log (
  seq INTEGER PRIMARY KEY,
  receipt_id TEXT NOT NULL REFERENCES receipts(id),
  type TEXT NOT NULL,
  created_at TEXT NOT NULL,
  prev_hash TEXT NOT NULL,
  entry_hash TEXT NOT NULL
);
CREATE TABLE gate_decisions (
  id TEXT PRIMARY KEY,
  seat_id TEXT,
  answer_hash TEXT NOT NULL,
  step_failed TEXT,
  released INTEGER NOT NULL CHECK (released IN (0,1)),
  human_released_at TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE outcome_evidence (
  id TEXT PRIMARY KEY,
  outcome_seq INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('publication','preprint','patent_application','trial_registration','regulatory_decision','product_release','internal_report','self_report')),
  reference TEXT NOT NULL,
  verified_at TEXT
);
CREATE TABLE legacy_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  inactivity_months INTEGER NOT NULL DEFAULT 12 CHECK (inactivity_months BETWEEN 3 AND 36),
  heirs_json TEXT NOT NULL DEFAULT '[]',
  heirs_may_withdraw INTEGER NOT NULL DEFAULT 0,
  research_after_death INTEGER NOT NULL DEFAULT 0,
  embargo_years INTEGER NOT NULL DEFAULT 25,
  letter_ref TEXT,
  last_alive_at TEXT NOT NULL
);
CREATE TABLE blind_tests (
  id TEXT PRIMARY KEY,
  question TEXT NOT NULL,
  sealed_rules_hash TEXT NOT NULL,
  created_at TEXT NOT NULL,
  resolved_at TEXT,
  result_json TEXT
);
CREATE TABLE blind_test_items (
  id TEXT PRIMARY KEY,
  test_id TEXT NOT NULL REFERENCES blind_tests(id),
  source TEXT NOT NULL CHECK (source IN ('record','web','model','own_publications')),
  text TEXT NOT NULL,
  score_novelty INTEGER, score_feasibility INTEGER, score_usefulness INTEGER
);
-- Teil B (lokale Spiegel der Plattform-Objekte)
CREATE TABLE seats (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('seat','probe','pool','open_call')),
  licensee TEXT NOT NULL,
  purpose TEXT NOT NULL,
  success_criterion TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('requested','accepted','declined','running','ended','revoked')),
  quote_cap_chars INTEGER NOT NULL DEFAULT 600,
  starts_at TEXT, ends_at TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE royalty_ledger (
  seq INTEGER PRIMARY KEY,
  seat_id TEXT REFERENCES seats(id),
  kind TEXT NOT NULL CHECK (kind IN ('fee_share','milestone','royalty','payout','donation')),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  beneficiary TEXT NOT NULL,
  created_at TEXT NOT NULL,
  prev_hash TEXT NOT NULL,
  entry_hash TEXT NOT NULL,
  signature TEXT NOT NULL
);
```

---


## Aus `15_lernen_notebooks.md` (Learn, Notebooks)

Eingepflegt als Migration `V0011__learn_notebooks.sql` nach den Konventionen aus `03` (STRICT, Präfix-IDs
`dck_`, `ntp_` bzw. sprechende Schlüssel für die sieben Standard-Note-Types, `cnt_`, `crd_`, `rev_`, `nbk_`,
`nbo_`, `qza_`, Zeiten als INTEGER UTC ms). Ersetzt `review_cards`, `review_log`, `studio_items` und das alte
`quiz_attempts` aus `03`/`02`. Zusätzlich zum Entwurf: `card_notes.accepted_at` (Test 13), `card_notes.quote`
(Test 10), `reviews.prior_json` (Rückgängig, Test 14), `fsrs_params.scheduler`/`metric_before`/`metric_after`
(SM-2, Test 6), `notebooks.temporary` (Ad-hoc-Auswahl statt Studio), Anki-IDs für den Rundweg `.apkg`.
Begründung: `docs/DECISIONS.md` D-028.


## Aus `16_3d_drehen_hyperreal.md` (Anatomie, Kamera)

Eingepflegt als Migration `V0012__anatomy_camera.sql` nach den Konventionen aus `03`: `anatomy_regions` mit
sprechenden Schlüsseln (`frontal_lobe_l`, `n_medianus_r` …) und zusätzlicher Spalte `sort` für die stabile
automatische Zuordnung; `anatomy_assignment` mit `assigned_at` (INTEGER UTC ms); `camera_bookmarks` mit
Präfix `cbm_`, `created_at` als INTEGER UTC ms und eindeutigem Namen je Ansicht. Begründung: D-029.


## Aus `17_aktivitaet_gegenpruefung_bewahrung.md` (Zeugen, Bewahrung, Aktivitätsquellen)

Eingepflegt als Migration `V0013__witness_preservation.sql` nach den Konventionen aus `03`: Präfixe `wit_`,
`wpp_`, `pcp_`, `fxr_`; Zeiten als INTEGER UTC ms; `witnesses.ledger_seq` und `corroboration.ledger_seq` als
Fremdschlüssel auf `ledger_entries(seq)`; `witness_people.public_key` eindeutig; `activity_sources_policy` mit
den sieben neuen Quellen vorbelegt (alle aus). `hash_alg` an `ledger_entries` und `blocks` mit CHECK und
zwei Schutz-Triggern (unveränderlich nach dem Einfügen). Begründung: D-030.
