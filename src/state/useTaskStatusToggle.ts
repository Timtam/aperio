import { useCallback, useMemo } from 'react';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Task, TaskStatus } from '../api/types';
import { useDialogState } from './dialogStateContext';
import { useTaskActions } from './useTaskActions';

/**
 * A task's status, changed from any surface that shows tasks: the check box and
 * the Space key (`toggle`, §9.4), and a status chosen outright (`set`, the
 * "Status" submenu of a task's menu).
 *
 * What it means for the task's family, for its day and for who does it is the
 * core's (`host_core::task_status`), and so is what is said of it.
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
  const { press } = useTaskActions();
  const { invalidateData } = useDialogState();

  const change = useCallback(
    async (task: Task, status?: TaskStatus, say?: SayStatus): Promise<boolean> => {
      const { said, stands } = await press(task, status);
      // Even on a failure: what landed before it is real, and what lost its
      // answer may be.
      invalidateData();
      const { done, failed } = say ?? { done: announce, failed: announce };
      (stands === 'whole' ? done : failed)(said);
      return stands !== 'nothing';
    },
    [announce, press, invalidateData],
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
