// Among which tasks a family is looked for on the desktop (E13): what goes along
// is `descendantsOf`, shared with the phone.

import { descendantsOf } from '@aperio/shared';

import { getTasks } from '../api/client';
import type { Task, TaskList } from '../api/types';

/** Those of `shown` in the account of `task`. Two Vikunja servers may give
 *  different tasks the same number, and one names its parent by that. */
function ofItsAccount(
  task: Task,
  shown: readonly Task[],
  lists: Iterable<TaskList>,
): Task[] {
  const accounts = new Map([...lists].map((list) => [list.id, list.account_id]));
  const account = accounts.get(task.list_id);
  return shown.filter(
    (row) =>
      row.list_id === task.list_id ||
      (account != null && accounts.get(row.list_id) === account),
  );
}

/** Every subtask of `task` among the tasks `shown`, however deep. For a task that
 *  is shown itself, and its list with it. */
export function shownFamily(
  task: Task,
  shown: readonly Task[],
  lists: Iterable<TaskList>,
): Task[] {
  return descendantsOf(task.id, ofItsAccount(task, shown, lists));
}

/** The tasks the family of `task` is among: its own list as it is now, which the
 *  sidebar need not show, and those of `shown` in the other lists of its
 *  account. */
export async function readFamilyRows(
  task: Task,
  shown: readonly Task[],
  lists: Iterable<TaskList>,
): Promise<Task[]> {
  const own = await getTasks(task.list_id);
  const others = ofItsAccount(task, shown, lists).filter(
    (row) => row.list_id !== task.list_id,
  );
  return [...own, ...others];
}
