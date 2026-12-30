// A task is saved, deleted, moved and copied through the client of an app alone: it says what
// the edit was made from and whether it may wait (`TaskSave`), and tells who shows the task
// that it goes by a new id, or that the write found out who you are there. A direct call to
// the host leaves that out, and its caller would not say that a change waits.

import { shippedIn } from './sources';

const CALLS =
  /(?:invoke(?:<[^(]*>)?|hostCall)\(\s*['"`](?:(?:update|save|delete|copy)_task|move_family|change_task_status|create_(?:subtask|task_with_subtasks))['"`]/;

/** The sources under `folder` that ask the host to write a task. */
export const writingTasks = (folder: string): string[] =>
  shippedIn(folder)
    .filter(({ text }) => CALLS.test(text))
    .map(({ file }) => file);
