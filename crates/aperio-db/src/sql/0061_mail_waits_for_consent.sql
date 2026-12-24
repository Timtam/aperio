-- 0061: mail that waits for your word (stage 6 of the pending changes,
-- DESIGN-write-operations.md §9.5, 0056). What would mail the guests of an event and
-- did not go out with the save itself is sent only once you agreed (E12).
--
--   tells        1 where you want the guests to be told.
--   mail         'asked' while the change waits for your word, 'given' once you
--                agreed. Empty for one nobody was asked about yet.
ALTER TABLE write_operations ADD COLUMN tells INTEGER NOT NULL DEFAULT 0;
ALTER TABLE write_operations ADD COLUMN mail TEXT;
