-- 06 §1.11 / test 25: a block moves open → sealed → stamped, never skipping a state.
-- 03's write-once trigger allows open → stamped when every column is set at once; 06 forbids it.
CREATE TRIGGER blocks_bu_no_skip BEFORE UPDATE ON blocks
WHEN OLD.status = 'open' AND NEW.status = 'stamped'
BEGIN SELECT RAISE(ABORT, 'CORTEX_BLOCK_IMMUTABLE: a block is sealed before it is stamped'); END;
