-- Phase 6 "alive" (05 §15, §16). `memory_strength` of 03 §11.16 keeps the recall counters; 05 §16.1
-- and 03b name the columns of the forgetting curve, and 03b says "at least these columns". They are
-- added here, nullable: a row the recall log wrote has counters only until the first event of §16.2
-- (or the nightly settlement S8) gives it a state. `stability_days` NULL = the object never decays
-- (critical lessons, dead ends). `last_event_at` is UTC milliseconds like every time in 03.
ALTER TABLE memory_strength ADD COLUMN s REAL NULL CHECK (s IS NULL OR (s >= 0 AND s <= 1));
ALTER TABLE memory_strength ADD COLUMN stability_days REAL NULL CHECK (stability_days IS NULL OR stability_days > 0);
ALTER TABLE memory_strength ADD COLUMN last_event_at INTEGER NULL;
ALTER TABLE memory_strength ADD COLUMN reinforce_count INTEGER NOT NULL DEFAULT 0 CHECK (reinforce_count >= 0);
