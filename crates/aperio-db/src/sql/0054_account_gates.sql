-- 0054: the account gate (stage 1b-1b, DESIGN-write-operations.md §9.4.5a).
--
-- When a busy provider names a wait, Aperio asks the account nothing of its
-- own accord until it has passed. One row per account and scope: `account`
-- for the whole account, or the kind of data the provider's answer held
-- (`calendars`, `tasks`, `contacts`). Times are milliseconds since the Unix
-- epoch; `noted_at_ms` is when a wait was last named (NULL once the clock
-- went back behind the anchor), `anchored_at_ms` the moment the row's times
-- are read against (the newest note's, or the first read's after the clock
-- went back), `detail` what the provider answered (a BusyDetail word), where
-- its error said it. The rows stay on this device (never synced), go with
-- their account, and outlive a restart. A new table only: nothing existing
-- changes.
CREATE TABLE account_gates (
    account_id     TEXT    NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    scope          TEXT    NOT NULL,
    not_before_ms  INTEGER NOT NULL,
    noted_at_ms    INTEGER,
    anchored_at_ms INTEGER NOT NULL,
    detail         TEXT,
    PRIMARY KEY (account_id, scope)
);
