-- 05 §2.6: an account on this machine (`free_local`, Ollama) has no money budget but a time budget,
-- `ai_accounts.max_busy_minutes_per_day`. To add up the busy minutes of a day every usage row needs the
-- duration of its call.
ALTER TABLE ai_usage ADD COLUMN duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (duration_ms >= 0);
