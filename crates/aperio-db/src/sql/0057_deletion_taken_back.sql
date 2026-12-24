-- 0057: a deletion you took back while it may be arriving (stage 4 of the
-- pending changes, DESIGN-write-operations.md §9.4.2, 0056).
--
--   taken_back   1 once the task of a deletion was saved again after its request
--                went out: the deletion is not sent once more. Whether it arrived
--                is seen once the list was read again.
ALTER TABLE write_operations ADD COLUMN taken_back INTEGER NOT NULL DEFAULT 0;
