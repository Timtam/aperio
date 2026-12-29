// The rule an editor shows once the start of "this and all following" has moved; what is
// saved the core moves itself (`cal_core::series_tail`).

import { coreRule } from './core';
import { deviceDefaultZone, deviceZoneFacts } from './eventZoneForm';
import type { EventZoneCalendar } from './generated/EventZoneCalendar';
import { deviceZoneName, givenClock } from './recurrence';
import type { SeriesShift } from './types';

/** A rule of "this and all following", and where its start went. */
export interface TailRuleMove {
  rrule: string;
  /** The clock the series repeats on, and whether its calendar stores a series' end as a
   *  date (`endsByDateOf`). */
  series: { tzid?: string | null; all_day: boolean; endsByDate: boolean };
  /** The occurrence the rule names first: the cut, or the start it was set at. */
  from: string;
  /** The start the edit is read against. */
  opened: string;
  /** The start and the kind being written. */
  tail: { start: string; all_day: boolean };
  /** The target calendar's facts about zones, for a series that gets a time of day here. */
  calendar?: EventZoneCalendar | null;
  /** The zone it starts in then, where the editor's core names it; `calendar`'s default
   *  where not given. */
  zone?: string | null;
}

/** The zone a series starts in that gets a time of day by this edit; `null` for UTC, and
 *  for one that gets none. */
function timedZone(
  wasAllDay: boolean,
  isAllDay: boolean,
  calendar: EventZoneCalendar | null | undefined,
  named: string | null | undefined,
): string | null {
  if (!wasAllDay || isAllDay) return null;
  if (named !== undefined) return named;
  return deviceDefaultZone(calendar ?? null, deviceZoneFacts(deviceZoneName(), [])).zone;
}

/** The rule "this and all following" writes when its start moved, or why it cannot. */
export function movedTailRule(move: TailRuleMove): SeriesShift {
  const { rrule, series, from, opened, tail } = move;
  return coreRule('moved_rule', {
    rrule,
    clock: givenClock(series.tzid, series.all_day),
    ends_by_date: series.endsByDate,
    from,
    opened,
    to: { start: tail.start, all_day: tail.all_day },
    timed_zone: timedZone(series.all_day, tail.all_day, move.calendar, move.zone),
  });
}
