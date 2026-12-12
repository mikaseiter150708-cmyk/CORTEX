-- 06 §1.10: Forget clears the salt (and the envelope, record and object links); `claimed_at` is bound
-- by `entry_hash` (06 §2) and must stay, or a forgotten import no longer verifies (V5).
DROP TRIGGER ledger_bu_forget_only;
CREATE TRIGGER ledger_bu_forget_only BEFORE UPDATE ON ledger_entries
WHEN NOT (
      EXISTS (SELECT 1 FROM ledger_forget_permit p WHERE p.seq = OLD.seq)
  AND OLD.forgotten_at IS NULL
  AND NEW.seq = OLD.seq AND NEW.entry_id = OLD.entry_id AND NEW.op = OLD.op
  AND NEW.object_type = OLD.object_type AND NEW.refers_to_seq IS OLD.refers_to_seq
  AND NEW.author = OLD.author AND NEW.actor IS OLD.actor AND NEW.reaction IS OLD.reaction
  AND NEW.content_hash = OLD.content_hash AND NEW.sealed_at = OLD.sealed_at
  AND NEW.prev_hash = OLD.prev_hash AND NEW.entry_hash = OLD.entry_hash
  AND NEW.salt IS NULL AND NEW.record_id IS NULL AND NEW.object_id IS NULL
  AND NEW.object_version IS NULL AND NEW.payload_json IS NULL AND NEW.claimed_at IS OLD.claimed_at
  AND NEW.forgotten_at IS NOT NULL
  AND NEW.forgotten_by_seq > OLD.seq
  AND EXISTS (SELECT 1 FROM ledger_entries t WHERE t.seq = NEW.forgotten_by_seq AND t.op = 'tombstone')
)
BEGIN
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: update forbidden');
END;
