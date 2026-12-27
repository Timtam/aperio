-- A series that waits to be moved or split is compared with what its provider has by then. What
-- you had changed yourself, and what waited, is no news: the series and its occurrences as you
-- saw them with that.
ALTER TABLE replaced_items ADD COLUMN yours_json TEXT;
ALTER TABLE series_splits ADD COLUMN yours_json TEXT;
