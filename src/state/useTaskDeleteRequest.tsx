import { useCallback, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { isRecurringProjection, writeErrorMessage } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { deleteTask } from '../api/client';
import type { Task } from '../api/types';
import { todayIsoKey } from '../intl/taskDay';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { useCalendarStore } from './calendarStoreContext';
import { useDialogState } from './dialogStateContext';
import { taskDeleted } from './waitingWords';

/**
 * The Delete key on a task, in every place that lists tasks: the tasks view
 * and, since Toni asked on 2026-12-16, the day, week and month views, where
 * the key used to delete only events, and the backlog rail beside them.
 *
 * It asks first ("Aufgabe löschen"), then deletes. A task in a list Aperio
 * cannot edit is said and nothing is asked, as the calendar views do for an
 * event in such a calendar — first, as no other way deletes it either
 * (review round 1 of #310). A future turn of a recurring task (a projection)
 * has nothing of its own to delete: said, and nothing is asked — the task
 * itself is deleted in its editor or after "Go to the current task".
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
  const { invalidateData } = useDialogState();
  const { taskLists } = useCalendarStore();
  const [target, setTarget] = useState<Task | null>(null);

  const requestTaskDelete = useCallback(
    (task: Task) => {
      if (taskLists.find((list) => list.id === task.list_id)?.read_only === true) {
        announce(t('views.readOnlyTaskList.deleteRefused', { title: task.title }));
        return;
      }
      if (isRecurringProjection(task)) {
        announce(t('views.taskProjection.deleteRefused', { title: task.title }));
        return;
      }
      setTarget(task);
    },
    [announce, t, taskLists],
  );

  const performDelete = useCallback(
    async (task: Task) => {
      try {
        const deleted = await deleteTask({ task, today: todayIsoKey() });
        announce(await taskDeleted(deleted, t('dialogs.task.deleted', { title: task.title }), t));
        // The question is local view-state, so its close doesn't run
        // through DialogState — bump explicitly.
        invalidateData();
      } catch (err) {
        // A delete whose answer was lost may have landed: the view reads
        // again, as the row menu's Delete does (277).
        invalidateData();
        announce(writeErrorMessage(err, t));
      }
    },
    [announce, t, invalidateData],
  );

  const taskDeleteDialog = (
    <ConfirmDialog
      isOpen={target !== null}
      onClose={() => setTarget(null)}
      onConfirm={() => {
        if (target) void performDelete(target);
      }}
      title={t('dialogs.confirm.deleteTaskTitle')}
      message={t('dialogs.confirm.deleteTaskMessage', {
        title: target?.title ?? '',
      })}
    />
  );

  return { requestTaskDelete, taskDeleteDialog, taskDeleteOpen: target !== null };
}
