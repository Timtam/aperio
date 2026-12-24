-- 0058: a change Aperio made by itself (stage 5 of the pending changes,
-- DESIGN-write-operations.md §9.5, 0056).
--
--   by_itself    1 where nothing you wanted is in the change, as with what the
--                morning carries over: turned away it is said once, and gives way
--                to the next one that wants the same. One of yours stays until you
--                try it again or discard it.
ALTER TABLE write_operations ADD COLUMN by_itself INTEGER NOT NULL DEFAULT 0;
