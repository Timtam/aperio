import { useCallback, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { isRecurringProjection } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Task } from '../api/types';
import { useQuestions } from './useQuestions';
import { useTaskActions, useTellTask } from './useTaskActions';

/**
 * Deleting a task, by the Delete key or the menu, in every place that lists tasks. What is
 * asked before, and what is said after, comes from the core (`host_core::task_actions`).
 *
 * A future turn of a repeating task (a projection) has nothing of its own to delete: said,
 * and nothing is asked. The task itself is deleted in its editor or after "Go to the
 * current task".
 *
 * `taskDeleteDialog` is the question; the view renders it once.
 * `taskDeleteOpen` says it is open, and so holds the focus.
 */
export function useTaskDeleteRequest(): {
  requestTaskDelete: (task: Task) => void;
  taskDeleteDialog: ReactNode;
  taskDeleteOpen: boolean;
} {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { remove } = useTaskActions();
  const tell = useTellTask();
  const { begin, questionDialog } = useQuestions();

  const requestTaskDelete = useCallback(
    (task: Task) => {
      if (isRecurringProjection(task)) {
        announce(t('views.taskProjection.deleteRefused', { title: task.title }));
        return;
      }
      // The question about another one is still on its way, or up.
      const asker = begin();
      if (asker !== null) void tell(remove(task, asker));
    },
    [announce, begin, remove, tell, t],
  );

  return {
    requestTaskDelete,
    taskDeleteDialog: questionDialog,
    taskDeleteOpen: questionDialog !== null,
  };
}
