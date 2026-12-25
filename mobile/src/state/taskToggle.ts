import { todayIsoKey } from '@aperio/shared';
import type { SavedBy, StatusChanged, StatusPress, Task, TaskStatus } from '@aperio/shared';

import { changeTaskStatus } from '../api/client';
import { logLine } from '../api/logs';
import { statusPressed } from './waitingWords';

type Translate = (key: string, vars?: Record<string, unknown>) => string;

// The one shared check-off path for every task surface: the task list, the
// calendar's chips, the subtasks in the editor, the day-start review and the
// home screen's widget. What a press means for the task's family, for its day
// and for who does it is the core's (`host_core::task_status`); the desktop's
// `useTaskStatusActions` asks the same of it.

/** The tasks a check-off is under way for. */
const underWay = new Set<string>();

/**
 * A press on the check box of `task`; `null` where one is under way.
 *
 * A second tap before the first is through is the first again, from a row that
 * has not changed yet: it does nothing. The bridge would only start it once the
 * first has ended, and a repeating task could be done for its next turn too.
 *
 * `by` says where the tap was: what the provider turns away of one on the home
 * screen's widget stays in the list of the pending changes.
 */
export function applyTaskToggle(
  task: Task,
  { by = 'you' }: { by?: SavedBy } = {},
): Promise<StatusChanged> | null {
  if (underWay.has(task.id)) return null;
  underWay.add(task.id);
  // The moment of the tap, for measuring how long the write takes to leave:
  // the host logs the provider request, this line the start (TODO B13, 218).
  void logLine('info', 'task check-off: started');
  return changeTaskStatus({ task, today: todayIsoKey(), by }).finally(() => {
    underWay.delete(task.id);
  });
}

/** [`applyTaskToggle`] on a screen, with what to say about it. */
export async function checkOff(task: Task, t: Translate): Promise<StatusPress | null> {
  const change = applyTaskToggle(task);
  if (change == null) return null;
  return statusPressed(change, task.title, (became) => statusAnnounce(t, became, task.title), t);
}

/** Set `task` to `status`, where a surface knows it outright ("Mark done"). */
export function setTaskStatusTo(
  task: Task,
  status: TaskStatus,
  t: Translate,
  /** The surface's own sentence for the task itself. */
  done: string = statusAnnounce(t, status, task.title),
): Promise<StatusPress> {
  void logLine('info', `task status change to ${status}: started`);
  return statusPressed(
    changeTaskStatus({ task, status, today: todayIsoKey() }),
    task.title,
    () => done,
    t,
  );
}

/** The announce message for a check-off's resulting status. */
function statusAnnounce(t: Translate, status: TaskStatus, title: string): string {
  switch (status) {
    case 'completed':
      return t('mobile.completed', { title });
    case 'in_progress':
      return t('views.tasks.inProgressAnnounce', { title });
    case 'cancelled':
      return t('views.tasks.cancelledAnnounce', { title });
    case 'open':
      return t('mobile.reopened', { title });
  }
}
