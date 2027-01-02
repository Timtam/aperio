-- When each field of a synced row changed, where not all of them did with the newest change: an
-- edit of a title does not win over a newer edit of the day. {"others": <us>, "of": {<field>:
-- <us>}}, in microseconds since the epoch like `changed_us`. NULL where every field counts as
-- changed with `changed_us`, as every clock from before this column does.
ALTER TABLE sync_row_clock ADD COLUMN fields TEXT;

-- Every sound goes up once more: a build before this one may have taken one in that it could not
-- decrypt, and marked it as sent. Only what is to be sent is looked at, and one that is not what its
-- name says is fetched again.
DELETE FROM sync_assets_pushed;
