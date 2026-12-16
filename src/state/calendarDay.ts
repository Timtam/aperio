import { localDateKey } from '../intl/dateKey';
import type { ViewId } from './viewMath';

/** The views that stand on a day, and so on a week. */
export const CALENDAR_VIEWS: ReadonlySet<ViewId> = new Set([
  'day',
  'week',
  'month',
  'year',
  'agenda',
]);

/**
 * The day the calendar has selected (YYYY-MM-DD), for a new task to be
 * planned on (Toni, 2026-12-16): Alt+N, Alt+Shift+N and the toolbar's "New
 * task" fill it in as the planned date, as Enter on a day already does.
 *
 * The anchor, which the day, week, month and year views move with their
 * focus; the agenda moves its own focus, not the anchor, and names the
 * focused entry's day in `data-active-day` on its list (as the K key reads
 * it). None outside the calendar views — the tasks and contacts views stand
 * on no day —, so a task made there starts in the backlog, as before.
 */
export function selectedCalendarDay(
  view: ViewId,
  anchor: Date,
  root: ParentNode = document,
): string | undefined {
  if (!CALENDAR_VIEWS.has(view)) return undefined;
  const active = root.querySelector<HTMLElement>(
    '[data-active-view-root] [data-active-day]',
  )?.dataset.activeDay;
  return active || localDateKey(anchor);
}
