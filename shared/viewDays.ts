// The days a calendar view shows, the period after it, and the days offered by name
// (`cal_core::view_days`), as dates of this device.

import { coreRule } from './core';
import { localDateKey, parseDayKey } from './dateKey';
import type { DatedView } from './generated/DatedView';
import type { DayOffer } from './generated/DayOffer';

export type { DatedView, DayOffer };

function midnight(dayKey: string): Date {
  const day = parseDayKey(dayKey);
  if (day === null) throw new Error(`the core named no day: ${dayKey}`);
  return day;
}

/** The days `view` shows around `day`, each at its midnight. `weekStartsOn`: 0 = Sunday …
 *  6 = Saturday. */
export function viewDays(view: DatedView, day: Date, weekStartsOn: number): Date[] {
  const { first, last } = coreRule('view_days', view, localDateKey(day), weekStartsOn);
  const days = [midnight(first)];
  const end = midnight(last);
  for (let at = days[0]; at < end; days.push(at)) {
    at = new Date(at.getFullYear(), at.getMonth(), at.getDate() + 1);
  }
  return days;
}

/** From the first moment of `days` to the last one. */
export function rangeOf(days: readonly Date[]): { start: Date; end: Date } {
  const end = new Date(days[days.length - 1]);
  end.setHours(23, 59, 59, 999);
  return { start: days[0], end };
}

/** The day `view` stands on after a step to the next period, or to the one before. */
export function otherPeriod(view: DatedView, day: Date, back: boolean): Date {
  return midnight(coreRule('other_period', view, localDateKey(day), back));
}

/** The days offered by name today: today, tomorrow, the weekend and next week. */
export function dayOffers(weekStartsOn: number): DayOffer[] {
  return coreRule('day_offers', localDateKey(new Date()), weekStartsOn);
}
