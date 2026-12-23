import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { isImportantPriority, writeErrorMessage } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { updateTask } from '../api/client';
import type { Task, TaskPriority } from '../api/types';
import { useDialogState } from './dialogStateContext';
import { useTaskCascadeEnabled } from './taskCascadeContext';
import { withWaiting } from './waitingWords';

/**
 * Set a task's priority.
 *
 * Unlike status, priority carries no cascade — it's a plain single-row
 * `update_task` (spread the task so every other field stays intact; only
 * `priority` changes). Shared by the chip/row context menu
 * ({@link useChipContextMenu}) and the editor's per-subtask menu
 * (TaskDialog) so the write, the screen-reader announcement and the error
 * handling stay identical wherever a quick priority change is offered.
 *
 * Re-picking the task's current priority is a no-op: no write fires and no
 * (misleading) "set to …" announcement is made.
 *
 * The ANNOUNCEMENT follows the user's priority system. In the two-level one
 * there is no "set to medium" to report — a task became important or stopped
 * being important — and naming a level that system does not show would
 * describe a scale the user has switched off.
 */
export function useTaskPriorityAction(): (
  task: Task,
  next: TaskPriority,
) => Promise<void> {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  const { priorityScale } = useTaskCascadeEnabled();

  return useCallback(
    async (task: Task, next: TaskPriority): Promise<void> => {
      if (next === task.priority) return;
      try {
        const saved = await updateTask(
          { ...task, priority: next },
          { before: task, mayWait: true },
        );
        const said =
          priorityScale === 'two'
            ? t(
                isImportantPriority(next)
                  ? 'chipMenu.importantSet'
                  : 'chipMenu.importantCleared',
                { title: task.title },
              )
            : t('chipMenu.prioritySet', {
                title: task.title,
                priority: t(`dialogs.task.priority.${next}`),
              });
        announce(await withWaiting(said, [saved], t));
        invalidateData();
      } catch (err) {
        // A save whose answer was lost, or one that stands in part, may have
        // landed: the view reads again, as a failed status change does (277).
        invalidateData();
        announce(writeErrorMessage(err, t));
      }
    },
    [t, announce, invalidateData, priorityScale],
  );
}
