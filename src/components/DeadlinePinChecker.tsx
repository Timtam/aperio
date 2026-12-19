import { useEffect, useMemo, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Task } from '../api/types';
import {
  readFiredDayKey,
  shouldFireToday,
  useCurrentDayKey,
  writeFiredDayKey,
} from '../hooks/useCurrentDayKey';
import { todayIsoKey } from '../intl/taskDay';
import { filterDeadlinePinTargets, taskLane } from '@aperio/shared';
import { useCurrentUserByList } from '../state/currentUser';
import { useDialogState } from '../state/dialogStateContext';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import { useTasks } from '../state/useTasks';
import { silentBatchReads, writeSilentBatch, type SilentBatchReads } from './silentTaskBatch';

/**
 * Mount-once silent pin: tasks whose `deadline_date` is today get
 * `scheduled_date` set to today, so they appear on today's calendar
 * surfaces. Implements the "by"-deadline auto-pin we agreed on when
 * specifying the new time-fields model.
 *
 * Pin condition:
 *   - `deadline_date == today`
 *   - status is open or in_progress (terminal states left alone)
 *   - `scheduled_date != today` (already there → no-op)
 *
 * Other deadline configurations are handled elsewhere:
 *   - `deadline_date < today` (missed) → DayStartReviewDialog asks per
 *     row (in the deadlines section)
 *   - `deadline_date > today` (future) → nothing yet; the task lives in
 *     backlog or its scheduled day until it slips into one of the
 *     other branches
 *
 * The pin deliberately leaves `scheduled_time` untouched. A user who
 * set `deadline_time = 14:30` meant "by 14:30", not "at 14:30 I will
 * work on this". The chip still surfaces at 14:30 in the timed lane
 * via `taskTimeOnDay`'s deadline-side path.
 *
 * Ordering vs. DayStartReviewChecker: both fire in the same pass, and
 * neither waits for the other. No silent carry-over writes a task the pin
 * owns to the backlog (`cal_core::day_start::plan`): it carries it to
 * today, as the pin does, so whichever lands first, the task ends on
 * today, and should the pin's write fail, the carry-over still puts it
 * there. The second write finds the day changed and leaves the task alone
 * (`writeSilentBatch`). The pin itself does not snooze: it's silent and
 * idempotent, so there's no pestering to suppress.
 */
export function DeadlinePinChecker() {
  const { tasks, loading, taskListById } = useTasks();
  const currentUserByList = useCurrentUserByList(tasks);
  const { mode: dialogMode, frames, invalidateData } = useDialogState();
  const announce = useAnnouncer();
  const { t } = useTranslation();
  const { dayStartTrigger, hydrating } = useTaskCascadeEnabled();
  const todayKey = useCurrentDayKey();
  const firedRef = useRef<string | null>(readFiredDayKey('deadlinePin'));
  // What the pin reads before each write (`writeSilentBatch`): every open
  // dialog, not only the top one.
  const openFrames = useMemo(() => frames ?? [dialogMode], [frames, dialogMode]);
  const dialogNow = useRef(openFrames);
  const tasksNow = useRef(tasks);
  useEffect(() => {
    dialogNow.current = openFrames;
    tasksNow.current = tasks;
  }, [openFrames, tasks]);
  const laneOf = useMemo(
    () => taskLane((listId) => taskListById.get(listId)?.account_id),
    [taskListById],
  );

  useEffect(() => {
    if (loading || hydrating) return;
    if (!shouldFireToday(dayStartTrigger, firedRef.current, todayKey)) {
      return;
    }
    // Defer while an editor / dialog is open — silently changing
    // `scheduled_date` under an open task editor would let the user
    // save stale data and undo our pin a moment later. The pin writes
    // one task after the other, so it asks again before each write.
    if (dialogMode.kind !== 'none') return;
    // Don't silently pin a colleague's task to my today — wait until the
    // connected-user identity is resolved for every list (re-runs via the
    // `currentUserByList` dep), then skip tasks owned by someone else.
    if (!tasks.every((tk) => tk.list_id in currentUserByList)) return;
    const meFor = (listId: string) => currentUserByList[listId] ?? null;

    const targets = filterDeadlinePinTargets(tasks, meFor);
    firedRef.current = todayKey;
    writeFiredDayKey('deadlinePin', todayKey);
    if (targets.length === 0) return;

    void pinToToday(
      targets,
      silentBatchReads(tasksNow, dialogNow, laneOf),
      announce,
      t,
      invalidateData,
    );
  }, [
    loading,
    hydrating,
    tasks,
    currentUserByList,
    dayStartTrigger,
    todayKey,
    dialogMode.kind,
    laneOf,
    announce,
    t,
    invalidateData,
  ]);

  return null;
}

async function pinToToday(
  targets: Task[],
  reads: SilentBatchReads,
  announce: (message: string) => void,
  t: (key: string, values?: Record<string, unknown>) => string,
  invalidateData: () => void,
): Promise<void> {
  const today = todayIsoKey();
  const now = new Date().toISOString();
  // One after the other, as the phone does: side by side, many pinned
  // tasks set off the provider's throttling by themselves. A failure lets
  // the other tasks go; a busy provider holds back the rest of its account.
  const { written, failure } = await writeSilentBatch(
    targets,
    (task) => ({ ...task, scheduled_date: today, updated_at: now }),
    reads,
  );
  if (failure !== null) {
    console.warn('deadline pin update_task failed', failure);
    if (written.length > 0) invalidateData();
    return;
  }
  if (written.length === 0) return;
  announce(t('dialogs.deadlinePin.announce', { count: written.length }));
  invalidateData();
}
