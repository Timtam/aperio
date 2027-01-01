-- 0079: reminders of a task that its list does not store.
--
-- CalDAV, Google Tasks, Todoist and Vikunja keep no reminder of a task, or not the way
-- Aperio knows them. Such a reminder lives here, rings in Aperio, and goes to the user's
-- other devices by the sync. Nobody else on a shared list learns of it.
--
-- `task_id` is the series of a task Aperio repeats by itself, so that the next turn rings
-- as this one does, and else the id its provider gave the task.
--
-- An emptied list is stored as '[]', for the reason migration 0043 gives: whoever has not
-- heard of it yet has to have something to lose against.
CREATE TABLE task_local_reminders (
    list_id    TEXT NOT NULL,
    task_id    TEXT NOT NULL,
    reminders  TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (list_id, task_id)
);
