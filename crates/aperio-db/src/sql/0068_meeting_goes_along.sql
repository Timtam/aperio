-- How a meeting came to its event: 'made' for it, 'room' for the account's own room,
-- 'adopted' where it stood at the service already. NULL where nobody wrote it down.
ALTER TABLE event_meetings ADD COLUMN origin TEXT;

-- The meeting goes once its event is gone: 1 where its service tells the guests, 0 where it
-- does not. NULL where it stays.
ALTER TABLE event_meetings ADD COLUMN goes INTEGER;

-- A meeting of an account that is gone cannot be removed any more, only joined, and for that
-- the event has its link. From here on such a row goes with the account.
DELETE FROM event_meetings WHERE account_id NOT IN (SELECT id FROM accounts);
