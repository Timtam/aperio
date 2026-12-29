import type { SavedBy, Task, TaskActions, TaskTold } from '@aperio/shared';

import { logLine } from '../api/logs';

// The one shared check-off path for every task surface: the task list, the
// calendar's chips, the subtasks in the editor and the home screen's widget.
// What a press means for the task's family, for its day and for who does it is
// the core's (`host_core::task_status`).

/** The tasks a check-off is under way for. */
const underWay = new Set<string>();

/**
 * A press on the check box of `task`; `null` where one is under way.
 *
 * A second tap before the first is through is the first again, from a row that
 * has not changed yet: it does nothing. The core would only take it up once the
 * first has ended, and a repeating task could be done for its next turn too.
 *
 * `by` says where the tap was: what the provider turns away of one on the home
 * screen's widget stays in the list of the pending changes.
 */
export async function checkOff(
  task: Task,
  { press }: Pick<TaskActions, 'press'>,
  by: SavedBy = 'you',
): Promise<TaskTold | null> {
  if (underWay.has(task.id)) return null;
  underWay.add(task.id);
  // The moment of the tap, for measuring how long the write takes to leave:
  // the host logs the provider request, this line the start (TODO B13, 218).
  void logLine('info', 'task check-off: started');
  try {
    return await press(task, undefined, by);
  } finally {
    underWay.delete(task.id);
  }
}
