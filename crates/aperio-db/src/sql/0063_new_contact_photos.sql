-- 0063: a new contact waits with its picture (stage 7 of the pending changes,
-- DESIGN-write-operations.md §9.5, 0062). No contact carries that itself, and until its
-- provider has the contact, nobody else keeps it. It goes with the change.
CREATE TABLE new_contact_photos (
    operation_id TEXT NOT NULL PRIMARY KEY
                      REFERENCES write_operations (id) ON DELETE CASCADE,
    content_type TEXT NOT NULL,
    data         BLOB NOT NULL
);
