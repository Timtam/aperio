import { useCallback } from 'react';

import type { Task, TaskPriority } from '../api/types';
import { useTaskActions, useTellTask } from './useTaskActions';

/** Give a task another priority, from its menu or that of a subtask in the editor. */
export function useTaskPriorityAction(): (task: Task, next: TaskPriority) => Promise<void> {
  const { change } = useTaskActions();
  const tell = useTellTask();
  return useCallback(
    async (task, next) => {
      await tell(change(task, { change: 'priority', to: next }));
    },
    [change, tell],
  );
}
