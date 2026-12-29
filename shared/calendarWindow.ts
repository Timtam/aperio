// What the calendars show between two moments, as the core lays it out
// (`cal_core::calendar_window`): the days, and on each its rows, with every
// rule about them applied. The host answers with positions; here a row gets
// the event it shows, an occurrence of a series as a row of its own.

import { MINUTES_PER_DAY } from './dayGridLayout';
import { eventInstanceKey } from './eventKey';
import type { EventGroup } from './eventGroups';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { CalendarWindow } from './generated/CalendarWindow';
import type { DayOfEvent } from './generated/DayOfEvent';
import type { EventDays } from './generated/EventDays';
import type { EventOffers } from './generated/EventOffers';
import type { ShownOccurrence } from './generated/ShownOccurrence';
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

/** The days of a view and what stands on them. */
export interface CalendarView {
  /** The rows of each day something stands on, by its `YYYY-MM-DD` key. */
  days: ReadonlyMap<string, readonly WindowRow[]>;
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
}

export type LookAlike = readonly [CalendarEvent, CalendarEvent];

/** A view of nothing. */
export const EMPTY_VIEW: CalendarView = {
  days: new Map(),
  rows: new Map(),
  allDay: [],
  groups: [],
  lookAlikes: new Map(),
  offers: new Map(),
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
  const { events, shown, groups, days, offers } = window;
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
  return {
    days: byDay,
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
  };
}

const NO_ROWS: readonly WindowRow[] = [];

/** The rows of the day `dayKey`. */
export function rowsOn(view: CalendarView, dayKey: string): readonly WindowRow[] {
  return view.days.get(dayKey) ?? NO_ROWS;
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
