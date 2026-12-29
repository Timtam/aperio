// Which events mean the same appointment, as a dialog about one of them asks it: the
// core answers and writes (`cal_core::grouping`), a frontend shows it.

import { shownRow } from './calendarWindow';
import type { Grouping } from './generated/Grouping';
import type { GroupingOf } from './generated/GroupingOf';
import type { GroupingRow } from './generated/GroupingRow';
import type { Regrouped } from './generated/Regrouped';
import { hostCall } from './hostCall';
import { localTimeZone, seriesIdOf } from './recurrence';
import { noteSavedEvent } from './savedEventIds';
import type { Step } from './steps';
import type { CalendarEvent } from './types';

export type { Grouping, GroupingRow };

const asked = (event: CalendarEvent): GroupingOf => ({
  calendar_id: event.calendar_id,
  event_id: seriesIdOf(event),
  title: event.title,
  start: event.start,
});

/** What tells the rows of a {@link Grouping} apart. Not a joined string: an id may contain
 *  any character. */
export const groupingKey = (row: GroupingRow): string =>
  JSON.stringify([row.calendar_id, row.event_id]);

/** What the day shows of a row, to be opened; `null` where it shows nothing of it. */
export const shownOf = ({ event, occurrence }: GroupingRow): CalendarEvent | null =>
  event && shownRow(event, occurrence);

/**
 * The group of `event`, and what else its day shows. Whatever holds the event follows it
 * to the id it goes by now.
 */
export async function readGrouping(
  event: CalendarEvent,
  hiddenCalendars: string[],
  language: string,
): Promise<Grouping> {
  const of = asked(event);
  const grouping = await hostCall('grouping', {
    event: of,
    hidden_calendars: hiddenCalendars,
    language,
    device: localTimeZone(),
  });
  const { calendar_id } = event;
  noteSavedEvent({ id: of.event_id, calendar_id }, { id: grouping.event_id, calendar_id });
  return grouping;
}

/** Say that `event` and the one of `row` mean the same appointment. */
export async function groupWith(event: CalendarEvent, row: GroupingRow): Promise<Step<Regrouped>> {
  const other = shownOf(row);
  if (other === null) throw new Error('only what the day shows can join a group');
  return hostCall('group_with', { event: asked(event), other: asked(other) });
}

/** Take `event` out of its group. */
export const leaveGroup = (event: CalendarEvent): Promise<Regrouped> =>
  hostCall('leave_group', { event: asked(event) });
