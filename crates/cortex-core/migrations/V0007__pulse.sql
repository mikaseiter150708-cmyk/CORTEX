-- V0007__pulse.sql: aggregate for the Pulse tiles (spec/12_pulse_dashboard.md §6), in 03 conventions
-- (time as UTC milliseconds, D-009). Filled every minute by the pulse job, kept 13 months.
CREATE TABLE pulse_minutely (
  minute_at        INTEGER PRIMARY KEY CHECK (minute_at % 60000 = 0),   -- UTC ms at the start of the minute
  tokens_in        INTEGER NOT NULL DEFAULT 0,
  tokens_out       INTEGER NOT NULL DEFAULT 0,
  tokens_estimated INTEGER NOT NULL DEFAULT 0,       -- part of the tokens counted by tokenizer, not by the provider
  cost_minor       INTEGER NOT NULL DEFAULT 0,       -- cents of the account currency
  energy_mwh       INTEGER NULL,                     -- NULL = no reliable estimate (no sourced factor)
  water_ul         INTEGER NULL,
  co2_mg           INTEGER NULL,
  recalls          INTEGER NOT NULL DEFAULT 0,
  recall_p95_ms    INTEGER NULL,
  records_ingested INTEGER NOT NULL DEFAULT 0,
  sessions_live    INTEGER NOT NULL DEFAULT 0
) STRICT;
