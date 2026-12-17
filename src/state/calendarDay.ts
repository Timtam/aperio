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
 * task" fill it in as the planned date, as Enter on an empty day already
 * does.
 *
 * The anchor, which the day, week and month views move with their focus.
 * The agenda moves its own selection, not the anchor, and names the selected
 * entry's day in `data-active-day` on its list, focused or not; only an
 * empty agenda stands on its anchor. None where nothing names a day, so the
 * task starts in the backlog, as before: the tasks and contacts views; the
 * year view, which selects months, its anchor's day of the month being one
 * the user never chose nor heard; and the backlog rail beside the week and
 * month views, a region of its own that stands on no day (as for the K key),
 * where a new task belongs in the list the focus is in (review round 1 of
 * #310).
 */
export function selectedCalendarDay(
  view: ViewId,
  anchor: Date,
  doc: Document = document,
): string | undefined {
  if (!CALENDAR_VIEWS.has(view) || view === 'year') return undefined;
  if (doc.activeElement?.closest('[data-region="backlog"]')) return undefined;
  const active = doc.querySelector<HTMLElement>(
    '[data-active-view-root] [data-active-day]',
  )?.dataset.activeDay;
  return active || localDateKey(anchor);
}
