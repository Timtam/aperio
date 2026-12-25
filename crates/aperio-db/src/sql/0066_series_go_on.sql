-- A new series its provider makes in several steps may stand and not be whole. What waits says
-- so, names the key it went out under last (one that was taken back is used up with its key), and
-- whether it was read there since.
ALTER TABLE write_operations ADD COLUMN unfinished INTEGER NOT NULL DEFAULT 0;
ALTER TABLE write_operations ADD COLUMN creation_key TEXT;
ALTER TABLE write_operations ADD COLUMN was_seen INTEGER NOT NULL DEFAULT 0;
