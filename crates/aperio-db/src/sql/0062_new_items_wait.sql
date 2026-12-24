-- 0062: what you create waits (stage 7 of the pending changes,
-- DESIGN-write-operations.md §9.5, 0056). Until its provider has it, Aperio names it
-- itself (`item_id`), and nothing outside this device ever hears that name.
--
--   stands_as    the id its provider gave it, until the list was read that has it.
--   known        what its provider had of the same name as it was sent, a JSON list of
--                ids: where the answer got lost, any other may be it.
--   looked       you are asked since its list was read: what that has of its name may be
--                it. Asked about something else, nobody looked yet.
ALTER TABLE write_operations ADD COLUMN stands_as TEXT;
ALTER TABLE write_operations ADD COLUMN known TEXT;
ALTER TABLE write_operations ADD COLUMN looked INTEGER NOT NULL DEFAULT 0;

-- What became of the names Aperio gave: an open editor or a reminder may still ask for
-- one. Kept for a month.
CREATE TABLE own_names (
    name        TEXT    NOT NULL PRIMARY KEY,
    account_id  TEXT    NOT NULL,
    list_id     TEXT    NOT NULL,
    item_id     TEXT    NOT NULL,
    named_at_ms INTEGER NOT NULL
);
CREATE INDEX own_names_item ON own_names (account_id, list_id, item_id);
