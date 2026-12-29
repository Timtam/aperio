// The days of a calendar without a host: events that do not repeat, each on the days it
// covers. What the core makes of series, copies and meetings is tested where it is decided,
// in `cal_core::calendar_window`.

import {
  calendarView,
  type CalendarView,
  type CalendarWindow,
  type EventOffers,
  MINUTES_PER_DAY,
  localDateKey,
} from '@aperio/shared';

import type { CalendarEvent } from '../api/types';

/** What the row of a plain event offers. */
const OFFERS: EventOffers = {
  join: null,
  can: ['edit', 'move', 'copy', 'duplicate', 'group', 'colour', 'delete'],
};

/** What the host answers for calendars that hold `events`. */
export function windowOf(events: readonly CalendarEvent[]): CalendarWindow {
  const shown = events.map((event, at) => ({
    event: at,
    occurrence: null,
    days: daysOf(event),
  }));
  const keys = [...new Set(shown.flatMap(({ days }) => between(days.first, days.last)))].sort();
  return {
    events: [...events],
    shown,
    groups: [],
    offers: events.map(() => OFFERS),
    days: keys.map((day) => ({
      day,
      look_alike: null,
      rows: shown
        .filter(({ days }) => days.first <= day && day <= days.last)
        .map(({ event: at, days }) => {
          const event = events[at];
          const covered = between(days.first, days.last);
          const minute = (iso: string) => {
            const at = new Date(iso);
            return at.getHours() * 60 + at.getMinutes();
          };
          const ends = new Date(event.end);
          return {
            shown: at,
            group_id: null,
            other_members: 0,
            calendar_ids: [event.calendar_id],
            diverged: false,
            day_of_event:
              covered.length > 1 ? { day: covered.indexOf(day) + 1, of: covered.length } : null,
            from_minute: event.all_day || day !== days.first ? 0 : minute(event.start),
            to_minute:
              event.all_day || localDateKey(ends) !== day ? MINUTES_PER_DAY : minute(event.end),
          };
        })
        .sort((a, b) => {
          const [one, two] = [events[a.shown], events[b.shown]];
          return Number(two.all_day) - Number(one.all_day) || a.from_minute - b.from_minute;
        }),
    })),
  };
}

/** The first and the last day an event covers: its end is the first moment after it. */
function daysOf({ start, end }: CalendarEvent) {
  const [from, to] = [new Date(start), new Date(end)];
  const last = new Date(Math.max(from.getTime(), to.getTime() - 1));
  return { first: localDateKey(from), last: localDateKey(last) };
}

/** The day keys from `first` to `last`. */
function between(first: string, last: string): string[] {
  const [year, month, day] = first.split('-').map(Number);
  const keys: string[] = [];
  for (let at = 0; keys[keys.length - 1] !== last; at += 1) {
    keys.push(localDateKey(new Date(year, month - 1, day + at)));
  }
  return keys;
}

/** The views built so far, by their events: a hook gives the same view until something
 *  changes. */
const views = new WeakMap<readonly unknown[], CalendarView>();

/** What `useCalendarView` gives while the calendars hold `events`. */
export function showing<Rest extends object>({
  events,
  ...rest
}: { events: readonly unknown[] } & Rest) {
  const view = views.get(events) ?? calendarView(windowOf(events as readonly CalendarEvent[]));
  views.set(events, view);
  return { view, ...rest };
}
