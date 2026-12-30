// The days of a calendar without a host: events that do not repeat, each on the days it
// covers, and tasks on the day they are planned for or else due. What the core makes of
// series, copies and meetings is tested where it is decided, in `cal_core::calendar_window`,
// and which tasks a day shows in `cal_core::tasks_in_view`.

import {
  calendarView,
  type CalendarView,
  type CalendarWindow,
  type EventOffers,
  MINUTES_PER_DAY,
  localDateKey,
} from '@aperio/shared';

import type { WindowDay } from '../../shared/generated/WindowDay';
import type { CalendarEvent, Task } from '../api/types';

/** What the row of a plain event offers. */
const OFFERS: EventOffers = {
  join: null,
  can: ['edit', 'move', 'copy', 'duplicate', 'group', 'colour', 'delete'],
};

interface Planned {
  tasks?: readonly Task[];
  /** The days the turns to come of a repeating task fall on, by its id. */
  turns?: Readonly<Record<string, readonly string[]>>;
}

/** What the host answers for calendars that hold `events`, with these tasks. */
export function windowOf(
  events: readonly CalendarEvent[],
  { tasks = [], turns = {} }: Planned = {},
): CalendarWindow {
  const shown = events.map((event, at) => ({
    event: at,
    occurrence: null,
    days: daysOf(event),
  }));
  const rows = tasks.flatMap((task, at) => {
    const own = task.scheduled_date ?? task.deadline_date;
    const isDue = task.scheduled_date == null;
    const row = {
      task: at,
      time: (isDue ? task.deadline_time : task.scheduled_time) ?? null,
      end_time: (isDue ? null : task.scheduled_end_time) ?? null,
      is_due: isDue,
    };
    const toCome = (turns[task.id] ?? []).map((day) => ({ day, row: { ...row, to_come: true } }));
    return own ? [{ day: own, row: { ...row, to_come: false } }, ...toCome] : toCome;
  });
  const keys = [
    ...new Set([
      ...shown.flatMap(({ days }) => between(days.first, days.last)),
      ...rows.map(({ day }) => day),
    ]),
  ].sort();
  return {
    events: [...events],
    shown,
    groups: [],
    offers: events.map(() => OFFERS),
    tasks: tasks.map((task) => ({ task, below: null, above: null })),
    days: keys.map((day) => inOrder({
      day,
      look_alike: null,
      tasks: rows.filter((it) => it.day === day).map(({ row }) => row),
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

/** A day, its rows and its timed tasks as the clock goes. */
export function inOrder(day: Omit<WindowDay, 'in_order'>): WindowDay {
  const minutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));
  const all: { at: number; one: WindowDay['in_order'][number] }[] = [
    ...day.rows.map(({ from_minute }, row) => ({ at: from_minute, one: { row } })),
    ...day.tasks.flatMap(({ time }, task) =>
      time === null ? [] : [{ at: minutes(time), one: { task } }],
    ),
  ];
  return { ...day, in_order: all.sort((a, b) => a.at - b.at).map(({ one }) => one) };
}

/** The days on which a task of `day` comes again every `step` days, for eight weeks. */
export function turnsAfter(day: string, step: number): string[] {
  const [year, month, date] = day.split('-').map(Number);
  const turns = [];
  for (let at = step; at <= 56; at += step) {
    turns.push(localDateKey(new Date(year, month - 1, date + at)));
  }
  return turns;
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
const views = new WeakMap<readonly unknown[], { tasks: unknown; view: CalendarView }>();

/** What `useCalendarView` gives while the calendars hold `events` and the lists `tasks`. */
export function showing<Rest extends object>({
  events,
  tasks,
  turns,
  ...rest
}: {
  events: readonly unknown[];
  tasks?: readonly unknown[];
  turns?: Planned['turns'];
} & Rest) {
  let known = views.get(events);
  if (known?.tasks !== tasks || known === undefined) {
    const planned = { tasks: tasks as readonly Task[] | undefined, turns };
    const window = windowOf(events as readonly CalendarEvent[], planned);
    known = { tasks, view: calendarView(window) };
    views.set(events, known);
  }
  return { view: known.view, ...rest };
}
