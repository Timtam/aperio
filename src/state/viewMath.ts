import { type DatedView, otherPeriod } from '@aperio/shared';
import { startOfDay } from 'date-fns';

/** The desktop's views, and what each of them pages by. */

export type ViewId =
  | 'day'
  | 'week'
  | 'month'
  | 'year'
  | 'agenda'
  | 'tasks'
  | 'contacts';

export const VIEWS: ViewId[] = [
  'day',
  'week',
  'month',
  'year',
  'agenda',
  'tasks',
  'contacts',
];

/** What each view pages by; the contacts have no date. */
const PAGES: Record<ViewId, DatedView | null> = {
  day: 'day',
  week: 'week',
  month: 'month',
  year: 'year',
  agenda: 'agenda',
  tasks: 'month',
  contacts: null,
};

/** The day the active view stands on after a step to the next period, or to the one
 *  before (`back`). */
export function turned(view: ViewId, date: Date, back: boolean): Date {
  const pages = PAGES[view];
  return pages === null ? date : otherPeriod(pages, date, back);
}

/** Today, anchored at midnight. */
export function today(): Date {
  return startOfDay(new Date());
}
