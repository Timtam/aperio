-- 0060: whose midnights the whole days are (stage 6 of the pending changes,
-- DESIGN-write-operations.md §9.5). The copies of what the providers have (0019) and the
-- changes that wait (0056) hold a whole day as the midnight of the device it was read
-- on, and the same day is another instant after a journey. This device's own, never
-- synchronised.
--
--   zone         the IANA zone these midnights are in. No row where nobody noted it yet.
CREATE TABLE day_zone (
    one  INTEGER NOT NULL PRIMARY KEY CHECK (one = 1),
    zone TEXT    NOT NULL
);
