import { occurrenceWrite, openedCopy, type ExceptionCalendar } from './occurrenceWrite';
import {
  isProviderOverride,
  isSeriesOccurrence,
  seriesIdOf,
  type RecurringEventLike,
} from './recurrence';

/**
 * Which event the meeting an open editor makes, takes over or removes belongs to: with
 * "only this event" the one date of a series, else what the editor is open on.
 */
export interface MeetingPlace<E> {
  event: E;
  /** Names the open editor: the same while what it saves is switched. */
  session: string;
  /** An event on its own or a series opened as such, one date of a series, or the series
   *  an occurrence was opened from. */
  kind: 'event' | 'date' | 'series';
  /** The calendar keeps no changed occurrence inside a series: a save makes this one an
   *  event of its own, and only that one can have a meeting of its own. */
  ownFirst: boolean;
}

/** `row`, `occurrence` and `scope` as `occurrenceWrite` takes them. */
export function meetingPlace<
  E extends RecurringEventLike & { etag?: string | null; pending?: unknown },
>(open: {
  row: E | null;
  occurrence?: string | null;
  calendar: ExceptionCalendar | null | undefined;
  scope: 'occurrence' | 'this_and_future' | 'series';
}): MeetingPlace<E> | null {
  const { row, occurrence, calendar } = open;
  if (!row) return null;
  // An occurrence its provider keeps is only ever opened as the one it is.
  const scope = isProviderOverride(row) ? 'occurrence' : open.scope;
  const write = occurrenceWrite({ row, occurrence, calendar, scope });
  const session = `${row.id} ${occurrence ?? ''}`;
  const at = (id: string): E => ({ ...openedCopy(row), id });
  if (write.kind === 'in-place') {
    return { event: at(write.id), session, kind: 'date', ownFirst: false };
  }
  const isOccurrence = occurrence != null || isSeriesOccurrence(row);
  return {
    event: at(seriesIdOf(row)),
    session,
    kind: isOccurrence && scope !== 'series' ? 'series' : 'event',
    ownFirst: write.kind === 'carve-out',
  };
}

/** What the core found out about the meeting there (`EventMeetingInspection`). */
interface FoundMeeting {
  binding: object | null;
  of_series: boolean;
  meeting: object | null;
}

/** Whether the meeting found at `place` is that of a whole series, opened from one of its
 *  dates: removing it takes it from all of them. */
export function isMeetingOfSeries(
  place: Pick<MeetingPlace<unknown>, 'kind'>,
  found: FoundMeeting | null,
): boolean {
  return found?.binding != null && (place.kind === 'series' || found.of_series);
}

/**
 * The sentence beside the buttons: whose the meeting is, and in a series whether it is for
 * the one date or for all. `null` where nothing needs saying.
 */
export function meetingNoteKey(
  place: Pick<MeetingPlace<unknown>, 'kind' | 'ownFirst'>,
  found: FoundMeeting | null,
): string | null {
  if (found?.binding != null) {
    if (isMeetingOfSeries(place, found)) return 'conferencing.meetingOwnedBySeries';
    return place.kind === 'date'
      ? 'conferencing.meetingOwnedByDate'
      : 'conferencing.meetingOwned';
  }
  if (found?.meeting != null) return 'conferencing.meetingNotOwned';
  if (place.ownFirst) return 'conferencing.saveAsOwnEventFirst';
  if (place.kind === 'date') return 'conferencing.meetingForDate';
  return place.kind === 'series' ? 'conferencing.meetingForSeries' : null;
}
