-- V0006__custody.sql: 11 part A (local custody) and the local mirrors of part B, in 03 conventions.
-- Hashes and signatures as BLOB, times in ms. Nothing here is used before phase 10.

CREATE TABLE key_split (
  version    INTEGER PRIMARY KEY,
  scheme     TEXT    NOT NULL CHECK (scheme IN ('2of3','3of5')),
  created_at INTEGER NOT NULL,
  revoked_at INTEGER NULL
) STRICT;

CREATE TABLE key_shares (
  id            TEXT    PRIMARY KEY,
  split_version INTEGER NOT NULL REFERENCES key_split(version),
  holder_kind   TEXT    NOT NULL CHECK (holder_kind IN ('keychain','kit','trusted_person','steward','heir')),
  holder_label  TEXT    NOT NULL,
  fingerprint   BLOB    NOT NULL,
  created_at    INTEGER NOT NULL,
  revoked_at    INTEGER NULL
) STRICT;

CREATE TABLE terms_versions (
  version    INTEGER PRIMARY KEY,
  terms_json TEXT    NOT NULL CHECK (json_valid(terms_json)),
  signature  BLOB    NOT NULL,
  created_at INTEGER NOT NULL,
  ledger_seq INTEGER NOT NULL
) STRICT;

CREATE TABLE receipts (
  id         TEXT    PRIMARY KEY,
  type       TEXT    NOT NULL,
  actor_kind TEXT    NOT NULL,
  actor_name TEXT    NOT NULL,
  purpose    TEXT    NULL,
  body_json  TEXT    NOT NULL CHECK (json_valid(body_json)),
  signature  BLOB    NOT NULL,
  created_at INTEGER NOT NULL,
  ledger_seq INTEGER NULL
) STRICT;

CREATE TABLE audit_log (                            -- hash-chained, append-only like the ledger
  seq        INTEGER PRIMARY KEY,
  receipt_id TEXT    NOT NULL REFERENCES receipts(id),
  type       TEXT    NOT NULL,
  created_at INTEGER NOT NULL,
  prev_hash  BLOB    NOT NULL CHECK (length(prev_hash) = 32),
  entry_hash BLOB    NOT NULL CHECK (length(entry_hash) = 32)
) STRICT;
CREATE TRIGGER audit_log_bd_never BEFORE DELETE ON audit_log
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: audit log is append-only'); END;
CREATE TRIGGER audit_log_bu_never BEFORE UPDATE ON audit_log
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: audit log is append-only'); END;

CREATE TABLE gate_decisions (
  id                TEXT    PRIMARY KEY,
  seat_id           TEXT    NULL,
  answer_hash       BLOB    NOT NULL,
  step_failed       TEXT    NULL,
  released          INTEGER NOT NULL CHECK (released IN (0,1)),
  human_released_at INTEGER NULL,
  created_at        INTEGER NOT NULL
) STRICT;

CREATE TABLE outcome_evidence (
  id          TEXT    PRIMARY KEY,
  outcome_seq INTEGER NOT NULL,
  kind        TEXT    NOT NULL CHECK (kind IN ('publication','preprint','patent_application','trial_registration',
                                               'regulatory_decision','product_release','internal_report','self_report')),
  reference   TEXT    NOT NULL,
  verified_at INTEGER NULL
) STRICT;

CREATE TABLE legacy_settings (
  id                   INTEGER PRIMARY KEY CHECK (id = 1),
  inactivity_months    INTEGER NOT NULL DEFAULT 12 CHECK (inactivity_months BETWEEN 3 AND 36),
  heirs_json           TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(heirs_json)),
  heirs_may_withdraw   INTEGER NOT NULL DEFAULT 0 CHECK (heirs_may_withdraw IN (0,1)),
  research_after_death INTEGER NOT NULL DEFAULT 0 CHECK (research_after_death IN (0,1)),
  embargo_years        INTEGER NOT NULL DEFAULT 25,
  letter_ref           TEXT    NULL,
  last_alive_at        INTEGER NOT NULL
) STRICT;

CREATE TABLE blind_tests (
  id                TEXT    PRIMARY KEY,
  question          TEXT    NOT NULL,
  sealed_rules_hash BLOB    NOT NULL,
  created_at        INTEGER NOT NULL,
  resolved_at       INTEGER NULL,
  result_json       TEXT    NULL CHECK (result_json IS NULL OR json_valid(result_json))
) STRICT;

CREATE TABLE blind_test_items (
  id                TEXT    PRIMARY KEY,
  test_id           TEXT    NOT NULL REFERENCES blind_tests(id) ON DELETE CASCADE,
  source            TEXT    NOT NULL CHECK (source IN ('record','web','model','own_publications')),
  text              TEXT    NOT NULL,
  score_novelty     INTEGER NULL,
  score_feasibility INTEGER NULL,
  score_usefulness  INTEGER NULL
) STRICT;

CREATE TABLE seats (
  id                TEXT    PRIMARY KEY,
  kind              TEXT    NOT NULL CHECK (kind IN ('seat','probe','pool','open_call')),
  licensee          TEXT    NOT NULL,
  purpose           TEXT    NOT NULL,
  success_criterion TEXT    NOT NULL,
  status            TEXT    NOT NULL CHECK (status IN ('requested','accepted','declined','running','ended','revoked')),
  quote_cap_chars   INTEGER NOT NULL DEFAULT 600,
  starts_at         INTEGER NULL,
  ends_at           INTEGER NULL,
  created_at        INTEGER NOT NULL
) STRICT;

CREATE TABLE royalty_ledger (                       -- hash-chained, append-only
  seq          INTEGER PRIMARY KEY,
  seat_id      TEXT    NULL REFERENCES seats(id),
  kind         TEXT    NOT NULL CHECK (kind IN ('fee_share','milestone','royalty','payout','donation')),
  amount_minor INTEGER NOT NULL,
  currency     TEXT    NOT NULL,
  beneficiary  TEXT    NOT NULL,
  created_at   INTEGER NOT NULL,
  prev_hash    BLOB    NOT NULL CHECK (length(prev_hash) = 32),
  entry_hash   BLOB    NOT NULL CHECK (length(entry_hash) = 32),
  signature    BLOB    NOT NULL
) STRICT;
CREATE TRIGGER royalty_bd_never BEFORE DELETE ON royalty_ledger
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: royalty ledger is append-only'); END;
CREATE TRIGGER royalty_bu_never BEFORE UPDATE ON royalty_ledger
BEGIN SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: royalty ledger is append-only'); END;
