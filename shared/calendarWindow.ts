// What the calendars show between two moments, as the core lays it out
// (`cal_core::calendar_window`): the days, and on each its rows and its tasks,
// with every rule about them applied. The host answers with positions; here a
// row gets the event or the task it shows, an occurrence of a series and a turn
// of a task to come as one of its own.

import { MINUTES_PER_DAY } from './dayGridLayout';
import { eventInstanceKey } from './eventKey';
import { recurringSeriesTaskId, turnToCome } from './taskTurns';
import type { EventGroup } from './eventGroups';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { CalendarWindow } from './generated/CalendarWindow';
import type { DayOfEvent } from './generated/DayOfEvent';
import type { EventDays } from './generated/EventDays';
import type { EventOffers } from './generated/EventOffers';
import type { Message } from './generated/Message';
import type { ShownOccurrence } from './generated/ShownOccurrence';
import type { SubtaskProgress } from './generated/SubtaskProgress';
import type { Task } from './generated/Task';
import type { TaskRow } from './generated/TaskRow';
import type { CollapsedRow } from './groupedRow';
import { occurrenceRow } from './recurrence';

export type { CalendarWindow, EventDays };

/** One row of a day, and the part of the day it takes up. */
export interface WindowRow extends CollapsedRow<CalendarEvent> {
  /** From which to which minute of the day its clock shows it. */
  startMin: number;
  endMin: number;
  /** Which day of the event this is, for one that covers several. */
  dayOfEvent: DayOfEvent | null;
}

/** A task on one day. */
export interface DayTaskEntry {
  /** The task; for a turn to come one with the day and an id of its own
   *  (`isRecurringProjection`). */
  task: Task;
  /** The time it has on this day (`HH:MM:SS`); without one it belongs to the whole day. */
  time: string | null;
  /** Until when it is planned. */
  endTime: string | null;
  /** It stands here because it is due and not because it is planned. */
  isDue: boolean;
  /** How far the tasks below it are, where it has any. */
  below: SubtaskProgress | null;
  /** The title of the task it is below. */
  above: string | null;
}

/** One of a day that has a time: an appointment, or a task. */
export type DayGridItem =
  | { kind: 'event'; event: CalendarEvent; row: WindowRow }
  | { kind: 'task'; task: Task; entry: DayTaskEntry };

/** What stands on a day: as the clock goes, and what has no time. */
export interface DayItems {
  timed: readonly DayGridItem[];
  untimed: readonly DayTaskEntry[];
}

/** The days of a view and what stands on them. */
export interface CalendarView {
  /** The rows of each day something stands on, by its `YYYY-MM-DD` key. */
  days: ReadonlyMap<string, readonly WindowRow[]>;
  /** The tasks of these days, in the order of their priority and title. */
  dayTasks: ReadonlyMap<string, readonly DayTaskEntry[]>;
  /** The rows and the tasks of these days in one ({@link itemsOn}). */
  items: ReadonlyMap<string, DayItems>;
  /** The same tasks, each once and as it is stored. */
  tasks: readonly Task[];
  /** The same rows by the event and the day ({@link rowOf}). */
  rows: ReadonlyMap<string, WindowRow>;
  /** The all-day events that have a row on some day, each once: what a bar
   *  across the days draws. */
  allDay: readonly { event: CalendarEvent; days: EventDays }[];
  /** The groups the events belong to, each whole. */
  groups: readonly EventGroup[];
  /** Two of a day that look like one appointment, by its key: an offer to group them. */
  lookAlikes: ReadonlyMap<string, LookAlike>;
  /** What each event offers ({@link offersOf}). */
  offers: ReadonlyMap<string, EventOffers>;
  /** Which calendars were never read for these days: an empty one may be none there. */
  unread: Message | null;
}

export type LookAlike = readonly [CalendarEvent, CalendarEvent];

/** A view of nothing. */
export const EMPTY_VIEW: CalendarView = {
  days: new Map(),
  dayTasks: new Map(),
  items: new Map(),
  tasks: [],
  rows: new Map(),
  allDay: [],
  groups: [],
  lookAlikes: new Map(),
  offers: new Map(),
  unread: null,
};

/** An event as it is shown, or one occurrence of it as a row of its own. */
export function shownRow(
  event: CalendarEvent,
  occurrence: ShownOccurrence | null,
): CalendarEvent {
  if (occurrence === null) return event;
  return occurrenceRow(event, new Date(occurrence.start), new Date(occurrence.end));
}

export function calendarView(window: CalendarWindow): CalendarView {
  const { events, shown, groups, days, offers, tasks, unread } = window;
  const drawnAs = shown.map(({ event, occurrence }) => shownRow(events[event], occurrence));
  const groupById = new Map(groups.map((group) => [group.id, group]));
  const drawn = new Set<number>();
  const byDay = new Map(
    days.map(({ day, rows: ofDay }) => [
      day,
      ofDay.map((row): WindowRow => {
        drawn.add(row.shown);
        const group = row.group_id === null ? undefined : groupById.get(row.group_id);
        return {
          event: drawnAs[row.shown],
          ...(group && { group }),
          otherMembers: row.other_members,
          calendarIds: row.calendar_ids,
          diverged: row.diverged,
          dayOfEvent: row.day_of_event,
          startMin: row.from_minute,
          endMin: row.to_minute,
        };
      }),
    ]),
  );
  const entry = (row: TaskRow, day: string): DayTaskEntry => {
    const { task, below, above } = tasks[row.task];
    return {
      task: row.to_come ? turnToCome(task, day) : task,
      time: row.time,
      endTime: row.end_time,
      isDue: row.is_due,
      // Of the turn that stands there now, as `pending` is.
      below: row.to_come ? null : below,
      above,
    };
  };
  const dayTasks = new Map(
    days.map(({ day, tasks: ofDay }) => [day, ofDay.map((row) => entry(row, day))]),
  );
  const items = days.map(({ day, in_order }): [string, DayItems] => {
    const [rows, entries] = [byDay.get(day) ?? [], dayTasks.get(day) ?? []];
    const timed = in_order.map((one): DayGridItem => {
      if ('row' in one) {
        const row = rows[one.row];
        return { kind: 'event', event: row.event, row };
      }
      const entry = entries[one.task];
      return { kind: 'task', task: entry.task, entry };
    });
    return [day, { timed, untimed: entries.filter(({ time }) => time === null) }];
  });
  return {
    days: byDay,
    dayTasks,
    items: new Map(items),
    tasks: tasks.map(({ task }) => task),
    rows: new Map(
      [...byDay].flatMap(([dayKey, rows]) => rows.map((row) => [rowKey(row.event, dayKey), row])),
    ),
    allDay: shown.flatMap((one, at) =>
      drawn.has(at) && drawnAs[at].all_day ? [{ event: drawnAs[at], days: one.days }] : [],
    ),
    groups,
    lookAlikes: new Map(
      days.flatMap(({ day, look_alike: pair }): [string, LookAlike][] =>
        pair === null ? [] : [[day, [drawnAs[pair[0]], drawnAs[pair[1]]]]],
      ),
    ),
    offers: new Map(shown.map((one, at) => [eventInstanceKey(drawnAs[at]), offers[one.event]])),
    unread,
  };
}

const NO_ROWS: readonly WindowRow[] = [];

/** The rows of the day `dayKey`. */
export function rowsOn(view: CalendarView, dayKey: string): readonly WindowRow[] {
  return view.days.get(dayKey) ?? NO_ROWS;
}

const NO_TASKS: readonly DayTaskEntry[] = [];

/** The tasks of the day `dayKey`. */
export function tasksOn(view: CalendarView, dayKey: string): readonly DayTaskEntry[] {
  return view.dayTasks.get(dayKey) ?? NO_TASKS;
}

const NOTHING: DayItems = { timed: [], untimed: [] };

/** What stands on the day `dayKey`, one after the other: the appointments, and the tasks
 *  that have a time, as the clock goes. */
export function itemsOn(view: CalendarView, dayKey: string): DayItems {
  return view.items.get(dayKey) ?? NOTHING;
}

/** The task as it is stored: for a turn to come the one that repeats, for any other
 *  itself. */
export function taskBehind(view: CalendarView, task: Task): Task {
  const id = recurringSeriesTaskId(task.id);
  return view.tasks.find((stored) => stored.id === id) ?? task;
}

function rowKey(event: CalendarEvent, dayKey: string): string {
  return `${eventInstanceKey(event)}@${dayKey}`;
}

/** The row of an event on the day `dayKey`. */
export function rowOf(
  view: CalendarView,
  event: CalendarEvent,
  dayKey: string,
): WindowRow | undefined {
  return view.rows.get(rowKey(event, dayKey));
}

const NO_OFFERS: EventOffers = { join: null, can: [] };

/** What the row of an event in view offers. */
export function offersOf(view: CalendarView, event: CalendarEvent): EventOffers {
  return view.offers.get(eventInstanceKey(event)) ?? NO_OFFERS;
}

/** One entry of a list of appointments. */
export interface AgendaRow {
  dayKey: string;
  /** The device's midnight of that day. */
  day: Date;
  row: WindowRow;
}

/** The rows of a list of appointments: an event of days on each of its days, a
 *  timed one once and whole, on the day it begins. */
export function agendaRows(view: CalendarView): AgendaRow[] {
  return [...view.days].flatMap(([dayKey, rows]) => {
    const day = timeOn(dayKey, 0);
    return rows
      .filter((row) => row.event.all_day || (row.dayOfEvent?.day ?? 1) === 1)
      .map((row) => ({ dayKey, day, row: row.event.all_day ? row : { ...row, dayOfEvent: null } }));
  });
}

/** What the clock of the day `dayKey` shows `minute` minutes past midnight. */
function timeOn(dayKey: string, minute: number): Date {
  const [year, month, day] = dayKey.split('-').map(Number);
  return new Date(year, month - 1, day, 0, minute);
}

/**
 * From when to when a timed row runs on its day, written by `clock`. An event
 * that runs past midnight says the part that falls on the day: "23:00" to
 * "24:00", and "00:00" to "01:00" on the next.
 */
export function rowTimes(
  { event, dayOfEvent, startMin, endMin }: WindowRow,
  dayKey: string,
  clock: (at: Date) => string,
): { start: string; end: string } {
  if (dayOfEvent === null) {
    return { start: clock(new Date(event.start)), end: clock(new Date(event.end)) };
  }
  const at = (minute: number) => clock(timeOn(dayKey, minute));
  return { start: at(startMin), end: endMin === MINUTES_PER_DAY ? '24:00' : at(endMin) };
}
