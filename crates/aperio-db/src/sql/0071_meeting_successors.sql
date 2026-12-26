-- The series that go on with the meeting of another one: you split that, both carry the link
-- of the meeting, and its service holds one series for it. The one that starts first takes it
-- over once the one it was made for has no date left.
CREATE TABLE meeting_successors (
    account_id  TEXT NOT NULL,
    meeting_id  TEXT NOT NULL,
    calendar_id TEXT NOT NULL,
    event_id    TEXT NOT NULL,
    starts_at   TEXT NOT NULL,
    PRIMARY KEY (account_id, meeting_id, calendar_id, event_id)
);
