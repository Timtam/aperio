import type { CalendarEvent, EventDays } from '@aperio/shared';
import { localDateKey } from '@aperio/shared';

/**
 * One bar in the lane above the days of a week: an all-day event over the days
 * it covers, in a lane of its own where others cover them too.
 *
 * The week view has one lane, the month view one for each of its weeks.
 */
export interface AllDayBar {
  event: CalendarEvent;
  /** The first and the last column it covers, counted from 1. */
  startCol: number;
  endCol: number;
  /** Which lane it stands in, counted from 0. */
  lane: number;
  /** It began before these days, or goes on after them: the bar runs off that
   *  edge. */
  continuesBefore: boolean;
  continuesAfter: boolean;
}

/**
 * The bars over `days`, a run of days without a gap. The one that begins
 * furthest left comes first, the longest of those before the others, and each
 * takes the first lane that is free where it begins.
 */
export function buildAllDayBars(
  events: readonly { event: CalendarEvent; days: EventDays }[],
  days: readonly Date[],
): AllDayBar[] {
  if (days.length === 0) return [];
  const keys = days.map(localDateKey);
  const [from, to] = [keys[0], keys[keys.length - 1]];
  const bars = events
    .filter(({ days: { first, last } }) => first <= to && last >= from)
    .map(({ event, days: { first, last } }) => ({
      event,
      startCol: first < from ? 1 : keys.indexOf(first) + 1,
      endCol: last > to ? keys.length : keys.indexOf(last) + 1,
      continuesBefore: first < from,
      continuesAfter: last > to,
    }))
    .sort((a, b) => a.startCol - b.startCol || b.endCol - a.endCol);

  /** The last column taken in each lane. */
  const taken: number[] = [];
  return bars.map((bar) => {
    const free = taken.findIndex((col) => col < bar.startCol);
    const lane = free === -1 ? taken.length : free;
    taken[lane] = bar.endCol;
    return { ...bar, lane };
  });
}
