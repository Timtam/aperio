-- 0055: who you are at each account, as it answered last (stage 1b-1b-5a,
-- DESIGN-write-operations.md §9.4.5a; Toni 2026-12-21).
--
-- While a busy provider's named wait holds an account, Aperio asks it
-- nothing of its own accord, so it answers from here: `person` is your own
-- person in its task lists (a JSON TaskUser, NULL where the account has
-- none), `address` your own address at its calendars (NULL where it has
-- none). A `*_noted_at_ms` of NULL means never asked; times are
-- milliseconds since the Unix epoch. `noted_for` is the account row's
-- `updated_at` when it was noted: an account edited since (another server,
-- another user) reads as never asked. The rows stay on this device (never
-- synced), go with their account, and outlive a restart. A new table only:
-- nothing existing changes.
CREATE TABLE account_own_identity (
    account_id          TEXT    NOT NULL PRIMARY KEY
                                REFERENCES accounts(id) ON DELETE CASCADE,
    noted_for           TEXT    NOT NULL,
    person              TEXT,
    person_noted_at_ms  INTEGER,
    address             TEXT,
    address_noted_at_ms INTEGER
);
