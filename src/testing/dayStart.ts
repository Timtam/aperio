// The start of a day as the core hands it over, for tests of who begins it and who shows its
// review. What is due and when, what is done and how it is said is tested where it is
// decided: in `cal_core::day_start` and `host_core::day_start`.

import type { DayBegun, DayStartReview, ReviewReminders, ReviewRow, Task } from '@aperio/shared';

import { aTask } from './items';
import { words } from './removals';

/** A task of a review, and why it is there. */
export const row = (title: string, why = 'gestern', more: Partial<Task> = {}): ReviewRow => ({
  task: aTask({ id: title, title, ...more }),
  why: words(why),
});

export const reviewOf = (some: Partial<DayStartReview> = {}): DayStartReview => ({
  overdue: [],
  slipped: [],
  reminders: [],
  ...some,
});

export const slipped = (...titles: string[]): DayStartReview =>
  reviewOf({ slipped: titles.map((title) => row(title)) });

export const REMINDERS: ReviewReminders[] = [
  { of: 'planned_today', summary: words('Für heute geplant'), rows: [row('Brot', 'heute')] },
];

export const dayBegun = (some: Partial<DayBegun> = {}): DayBegun => ({
  said: [],
  opens: false,
  notice: null,
  offers: [],
  ...some,
});
