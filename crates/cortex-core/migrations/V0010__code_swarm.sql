-- spec/14 Schema-Ergänzungen (Code Swarm, Agent Ops), adapted to 03 conventions (D-018):
-- STRICT tables, times as INTEGER UTC ms, session = coding conversation (conv_…), prefixed rule ids.
CREATE TABLE session_files (
  session_id    TEXT    NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  path          TEXT    NOT NULL,              -- relative to the project; excluded paths never stored
  reads         INTEGER NOT NULL DEFAULT 0 CHECK (reads >= 0),
  edits         INTEGER NOT NULL DEFAULT 0 CHECK (edits >= 0),
  creates       INTEGER NOT NULL DEFAULT 0 CHECK (creates >= 0),
  deletes       INTEGER NOT NULL DEFAULT 0 CHECK (deletes >= 0),
  lines_read    INTEGER NOT NULL DEFAULT 0 CHECK (lines_read >= 0),
  lines_changed INTEGER NOT NULL DEFAULT 0 CHECK (lines_changed >= 0),
  first_at      INTEGER NOT NULL,
  last_at       INTEGER NOT NULL,
  CHECK (last_at >= first_at),
  PRIMARY KEY (session_id, path)
) STRICT, WITHOUT ROWID;

CREATE TABLE session_file_edges (
  session_id TEXT    NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  from_path  TEXT    NOT NULL,
  to_path    TEXT    NOT NULL,
  kind       TEXT    NOT NULL CHECK (kind IN ('sequence','import')),
  weight     INTEGER NOT NULL DEFAULT 1 CHECK (weight >= 1),
  PRIMARY KEY (session_id, from_path, to_path, kind),
  FOREIGN KEY (session_id, from_path) REFERENCES session_files(session_id, path) ON DELETE CASCADE,
  FOREIGN KEY (session_id, to_path)   REFERENCES session_files(session_id, path) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE TABLE tool_role_rules (
  id            TEXT    PRIMARY KEY CHECK (id GLOB 'trr_*' AND length(id) = 30),
  role          TEXT    NOT NULL CHECK (role IN ('architect','test_runner','version_control','code_review','dependencies','deploy')),
  match_tool    TEXT    NULL,                  -- tool name, e.g. Bash, Read, Edit
  match_pattern TEXT    NULL,                  -- regex on command/arguments
  priority      INTEGER NOT NULL DEFAULT 100,  -- higher wins
  builtin       INTEGER NOT NULL DEFAULT 0 CHECK (builtin IN (0,1)),
  enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  created_at    INTEGER NOT NULL,
  CHECK (match_tool IS NOT NULL OR match_pattern IS NOT NULL)
) STRICT;
CREATE INDEX idx_tool_role_rules_pick ON tool_role_rules(enabled, priority DESC);

-- built-in rules (priority 100; own rules above 100 override, 14 test 9)
INSERT INTO tool_role_rules(id, role, match_tool, match_pattern, priority, builtin, enabled, created_at) VALUES
 ('trr_00000000000000000000000001','architect','TodoWrite',NULL,100,1,1,0),
 ('trr_00000000000000000000000002','architect','ExitPlanMode',NULL,100,1,1,0),
 ('trr_00000000000000000000000003','test_runner','Bash','\b(cargo (test|nextest)|pytest|vitest|jest|go test|swift test|npm (run )?test|pnpm (run )?test|yarn test)\b',100,1,1,0),
 ('trr_00000000000000000000000004','version_control','Bash','(^|[;&|]\s*)git\s',100,1,1,0),
 ('trr_00000000000000000000000005','code_review','Read',NULL,100,1,1,0),
 ('trr_00000000000000000000000006','code_review','Grep',NULL,100,1,1,0),
 ('trr_00000000000000000000000007','code_review','Glob',NULL,100,1,1,0),
 ('trr_00000000000000000000000008','dependencies','Bash','\b((npm|pnpm|yarn|bun) (install|add|i)\b|cargo add|pip3? install|uv (add|pip install)|brew install|go get)',100,1,1,0),
 ('trr_00000000000000000000000009','deploy','Bash','\b(deploy|publish|release|vercel|wrangler|fly deploy|cargo build --release|npm run build|xcodebuild)\b',90,1,1,0);
