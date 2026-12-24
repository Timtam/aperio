import type { Task } from '../api/types';
import { writeSilentBatch, type SilentBatchReads } from './silentTaskBatch';

/**
 * The silent "by"-deadline pin: tasks whose `deadline_date` is today get
 * `scheduled_date` set to today, so they appear on today's calendar surfaces.
 * Implements the "by"-deadline auto-pin we agreed on when specifying the new
 * time-fields model. The targets come from the core
 * (`filterDeadlinePinTargets`):
 *   - `deadline_date == today`
 *   - status is open or in_progress (terminal states left alone)
 *   - `scheduled_date != today` (already there → no-op)
 *   - never a project parent, never a colleague's task
 *
 * Other deadline configurations are handled elsewhere:
 *   - `deadline_date < today` (missed) → the day-start review asks per row
 *     (in the deadlines section)
 *   - `deadline_date > today` (future) → nothing yet; the task lives in
 *     backlog or its scheduled day until it slips into one of the other
 *     branches
 *
 * The pin deliberately leaves `scheduled_time` untouched. A user who set
 * `deadline_time = 14:30` meant "by 14:30", not "at 14:30 I will work on
 * this". The chip still surfaces at 14:30 in the timed lane via
 * `taskTimeOnDay`'s deadline-side path.
 *
 * It runs first in the morning's pass (`DayStartReviewChecker`), before the
 * review plans, as on the phone (`runDeadlinePin`): the review plans from what
 * the pin wrote, so it never asks about or carries a task the pin has just put
 * on today, and never writes one at the same time. The pin does not snooze:
 * it's silent and idempotent, so there's no pestering to suppress.
 *
 * One after the other, as the phone does: side by side, many pinned tasks set
 * off the provider's throttling by themselves. A failure lets the other tasks
 * go; a busy provider holds back the rest of its account. What it wrote comes
 * back (the planned copies, and each task as its write left it, in the same
 * order), and its sentence for the announcement: only when every write
 * landed, as on the phone (the list of the pending changes says a failure). What of it waits, the
 * pass says once for all it wrote. `today` is the pass's
 * day: one day for its plans, writes and markers, also where it runs past
 * midnight.
 */
export async function pinToToday(
  targets: readonly Task[],
  today: string,
  reads: SilentBatchReads,
  t: (key: string, values?: Record<string, unknown>) => string,
  landed: () => void,
): Promise<{ written: Task[]; sent: Task[]; sentence: string | null }> {
  if (targets.length === 0) return { written: [], sent: [], sentence: null };
  const now = new Date().toISOString();
  const { written, sent, failure } = await writeSilentBatch(
    targets,
    (task) => ({ ...task, scheduled_date: today, updated_at: now }),
    reads,
    landed,
  );
  if (failure !== null) {
    console.warn('deadline pin update_task failed', failure);
    return { written, sent, sentence: null };
  }
  return {
    written,
    sent,
    sentence: sent.length > 0 ? t('dialogs.deadlinePin.announce', { count: sent.length }) : null,
  };
}
