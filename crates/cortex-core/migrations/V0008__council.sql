-- V0008__council.sql: Council tables from spec/13_council_agenten.md "Schema-Ergänzungen", in 03 conventions
-- (prefixed ids, UTC ms, STRICT), plus monthly score snapshots for the Scoreboard lines (D-011).
CREATE TABLE council_runs (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'cou_*' AND length(id) = 30),
  question    TEXT    NOT NULL,
  origin      TEXT    NOT NULL CHECK (origin IN ('ui','cli') OR origin GLOB 'mcp:?*'),
  task_kind   TEXT    NOT NULL CHECK (task_kind IN ('code','debugging','writing','research','math','planning',
                                                    'design_critique','data','personal','other')),
  models_json TEXT    NOT NULL CHECK (json_valid(models_json)),
  recall_id   TEXT    NULL REFERENCES recall_log(id) ON DELETE SET NULL,
  recall_hash BLOB    NULL CHECK (recall_hash IS NULL OR length(recall_hash) = 32),  -- every model got these exact bytes
  status      TEXT    NOT NULL CHECK (status IN ('running','done','aborted','over_budget')),
  max_cost_minor INTEGER NULL,
  cost_minor  INTEGER NOT NULL DEFAULT 0,
  started_at  INTEGER NOT NULL,
  finished_at INTEGER NULL,
  answer_md   TEXT    NULL,
  agreement   TEXT    NULL CHECK (agreement IN ('agreed','partial','disputed'))
) STRICT;
CREATE INDEX idx_council_started ON council_runs(started_at DESC);

CREATE TABLE council_steps (
  id              TEXT    PRIMARY KEY CHECK (id GLOB 'cst_*' AND length(id) = 30),
  run_id          TEXT    NOT NULL REFERENCES council_runs(id) ON DELETE CASCADE,
  stage           TEXT    NOT NULL CHECK (stage IN ('arrive','recall','decompose','solve','verify','compose','answer','learn')),
  model           TEXT    NULL,
  subquestion_idx INTEGER NULL,
  content         TEXT    NULL,
  verdict         TEXT    NULL CHECK (verdict IN ('kept','declined','pending')),
  reason          TEXT    NULL,               -- e.g. 'contradicts les_…', 'arithmetic: 12*7 != 82'
  tokens_in       INTEGER NULL,
  tokens_out      INTEGER NULL,
  cost_minor      INTEGER NULL,
  created_at      INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_council_steps_run ON council_steps(run_id, created_at);

CREATE TABLE model_scores (
  model      TEXT    NOT NULL,
  task_kind  TEXT    NOT NULL,
  wins       REAL    NOT NULL DEFAULT 0,
  trials     INTEGER NOT NULL DEFAULT 0,
  score      REAL    NULL CHECK (score IS NULL OR score BETWEEN 0 AND 1),   -- Bayes mean, NULL while trials < 20
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (model, task_kind),
  CHECK (trials >= 20 OR score IS NULL)
) STRICT, WITHOUT ROWID;

CREATE TABLE model_score_snapshots (
  model     TEXT    NOT NULL,
  task_kind TEXT    NOT NULL,
  month     TEXT    NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
  wins      REAL    NOT NULL,
  trials    INTEGER NOT NULL,
  score     REAL    NULL,
  PRIMARY KEY (model, task_kind, month)
) STRICT, WITHOUT ROWID;
