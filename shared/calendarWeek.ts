// The calendar week a day is shown in: its number, its days and its words are the core's
// (`cal_core::calendar_week`).

import { coreRule } from './core';
import type { CalendarWeek } from './generated/CalendarWeek';
import type { CalendarWeeksInput } from './generated/CalendarWeeksInput';
import type { DayCalendarWeek } from './generated/DayCalendarWeek';

export type { CalendarWeek, CalendarWeeksInput, DayCalendarWeek };

/**
 * The calendar week each of `dayKeys` (`YYYY-MM-DD`, local days) is shown in,
 * in their order: one call for a month grid or a list. `weekStartsOn` is the
 * user's setting, 0 = Sunday … 6 = Saturday.
 */
export function calendarWeeks(dayKeys: string[], weekStartsOn: number): DayCalendarWeek[] {
  const input: CalendarWeeksInput = {
    days: dayKeys,
    weekStartsOn: ((weekStartsOn % 7) + 7) % 7,
  };
  return coreRule('calendar_weeks', input);
}

/** The calendar week one day is shown in. */
export function calendarWeekOf(dayKey: string, weekStartsOn: number): CalendarWeek {
  const [answer] = calendarWeeks([dayKey], weekStartsOn);
  if (answer === undefined) throw new Error('the core answered no week for one day');
  return answer.week;
}
