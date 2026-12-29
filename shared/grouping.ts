// Which events mean the same appointment, as a dialog about one of them asks it: the
// core answers and writes (`cal_core::grouping`), a frontend shows it.

import { shownRow, type LookAlike } from './calendarWindow';
import type { Grouping } from './generated/Grouping';
import type { GroupingOf } from './generated/GroupingOf';
import type { GroupingEvent } from './generated/GroupingEvent';
import type { Regrouped } from './generated/Regrouped';
import type { Message } from './generated/Message';
import { hostCall } from './hostCall';
import { localTimeZone, seriesIdOf } from './recurrence';
import { noteSavedEvent } from './savedEventIds';
import type { Step } from './steps';
import type { CalendarEvent } from './types';
import { visibilityStored } from './visibility';

export type { Grouping, GroupingEvent };

const asked = (event: CalendarEvent): GroupingOf => ({
  calendar_id: event.calendar_id,
  event_id: seriesIdOf(event),
  title: event.title,
  start: event.start,
});

/** What tells the rows of a {@link Grouping} apart. Not a joined string: an id may contain
 *  any character. */
export const groupingKey = (row: GroupingEvent): string =>
  JSON.stringify([row.calendar_id, row.event_id]);

/** What the day shows of a row, to be opened; `null` where it shows nothing of it. */
export const shownOf = ({ event, occurrence }: GroupingEvent): CalendarEvent | null =>
  event && shownRow(event, occurrence);

/**
 * The group of `event`, and what else its day shows. Whatever holds the event follows it
 * to the id it goes by now.
 */
export async function readGrouping(
  event: CalendarEvent,
  language: string,
): Promise<Grouping> {
  const of = asked(event);
  await visibilityStored();
  const grouping = await hostCall('grouping', {
    event: of,
    language,
    device: localTimeZone(),
  });
  const { calendar_id } = event;
  noteSavedEvent({ id: of.event_id, calendar_id }, { id: grouping.event_id, calendar_id });
  return grouping;
}

/** Say that these two mean the same appointment. */
export const groupWith = (event: CalendarEvent, other: CalendarEvent): Promise<Step<Regrouped>> =>
  hostCall('group_with', { event: asked(event), other: asked(other) });

/** Answer the offer to group two that look alike, and what to say about it. A pair that is
 *  not the same appointment is not offered again, on any device. */
export async function answerLookAlike(
  [first, second]: LookAlike,
  same: boolean,
): Promise<Message> {
  if (!same) {
    const pair = { first: asked(first), second: asked(second) };
    return (await hostCall('decline_group_suggestion', pair)).said;
  }
  const step = await groupWith(first, second);
  if (step.step === 'done') return step.said;
  if (step.step === 'refused') return step.why;
  throw new Error('grouping two events asks nothing');
}

/** Take `event` out of its group. */
export const leaveGroup = (event: CalendarEvent): Promise<Regrouped> =>
  hostCall('leave_group', { event: asked(event) });
