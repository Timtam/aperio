import { useCallback, useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { changeTaskStatus } from '../api/client';
import { todayIsoKey } from '../intl/taskDay';
import { useDialogState } from './dialogStateContext';
import { statusPressed } from './waitingWords';
import type { Task, TaskStatus } from '../api/types';

/**
 * A task's status, changed from any surface that shows tasks: the check box and
 * the Space key (`toggle`, §9.4), and a status chosen outright (`set`, the
 * "Status" submenu of a task's menu).
 *
 * What it means for the task's family, for its day and for who does it is the
 * core's (`host_core::task_status`). What is said names how many other tasks
 * went along ("X erledigt. 4 weitere Aufgaben wurden mit aktualisiert."), so
 * nobody thinks one row changed where several did.
 */

export interface TaskStatusActions {
  toggle: (task: Task) => Promise<void>;
  /** `true` when the task holds `status` afterwards; `false` when its own
   *  write was turned away (said already), so a surface does not treat it as
   *  done. What it says goes to `say` where given (a surface that decides where
   *  it shows), else it is announced. */
  set: (task: Task, status: TaskStatus, say?: SayStatus) => Promise<boolean>;
}

/** Where a surface wants the sentences of a status change. */
interface SayStatus {
  done: (sentence: string) => void;
  failed: (sentence: string) => void;
}

export function useTaskStatusActions(): TaskStatusActions {
  const announce = useAnnouncer();
  const { t } = useTranslation();
  const { invalidateData } = useDialogState();

  const change = useCallback(
    async (task: Task, status?: TaskStatus, say?: SayStatus): Promise<boolean> => {
      const press = await statusPressed(
        changeTaskStatus({ task, status, today: todayIsoKey() }),
        task.title,
        (became) => announceFor(t, became, task.title),
        t,
      );
      // Even on a failure: what landed before it is real, and what lost its
      // answer may be.
      invalidateData();
      const { done, failed } = say ?? { done: announce, failed: announce };
      (press.failed ? failed : done)(await press.sentence());
      return press.stands;
    },
    [announce, t, invalidateData],
  );

  const set = useCallback(
    async (task: Task, status: TaskStatus, say?: SayStatus): Promise<boolean> =>
      task.status === status || change(task, status, say),
    [change],
  );

  const toggle = useCallback(
    async (task: Task): Promise<void> => {
      await change(task);
    },
    [change],
  );

  return useMemo(() => ({ toggle, set }), [toggle, set]);
}

/** Only the check box. */
export function useTaskStatusToggle(): (task: Task) => Promise<void> {
  const { toggle } = useTaskStatusActions();
  return toggle;
}

function announceFor(
  t: (key: string, values?: Record<string, unknown>) => string,
  status: TaskStatus,
  title: string,
): string {
  switch (status) {
    case 'completed':
      return t('views.tasks.completedAnnounce', { title });
    case 'open':
      return t('views.tasks.reopenedAnnounce', { title });
    case 'in_progress':
      return t('views.tasks.inProgressAnnounce', { title });
    case 'cancelled':
      return t('views.tasks.cancelledAnnounce', { title });
  }
}
