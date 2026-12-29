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

/**
 * Which weekday a week visually starts on, as `date-fns`' `weekStartsOn`
 * (0 = Sunday … 6 = Saturday). Configurable per user (DESIGN.md §5.2,
 * synced pref `view.weekStart`). The week's number follows it: the ISO week
 * most of the displayed days fall in (`cal_core::calendar_week`).
 */
export type WeekStart = 0 | 1 | 2 | 3 | 4 | 5 | 6;

export const VIEWS: ViewId[] = [
  'day',
  'week',
  'month',
  'year',
  'agenda',
  'tasks',
  'contacts',
];

/** How far one press of a time field's minute spinner moves.
 *
 *  Minute-by-minute is the browser default, and it is a lot of presses for a
 *  half-past-nine meeting — Outlook steps in 5, Google in 15. `1` keeps the
 *  old behaviour for anyone who wants it. */
export const TIME_STEP_CHOICES = [1, 5, 10, 15, 30] as const;
export type TimeStepMinutes = (typeof TIME_STEP_CHOICES)[number];
export const DEFAULT_TIME_STEP: TimeStepMinutes = 15;

export function isValidTimeStep(n: number): n is TimeStepMinutes {
  return (TIME_STEP_CHOICES as readonly number[]).includes(n);
}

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
