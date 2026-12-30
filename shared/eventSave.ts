// What the guests of an event invited by a file are offered once its save stands.

import type { EventWritten } from './generated/EventWritten';
import {
  occurrenceUpdateOffer,
  sendsAfterSave,
  type InvitationSendOffer,
} from './invitationSend';
import { isSeriesOccurrence } from './recurrence';
import type { CalendarEvent } from './types';

export type { EventWritten };

/** Whether its series is without a detached occurrence: only then is there a gap to tell
 *  its guests of. Not yet while the event or the deletion of its slot waits, as what they
 *  are sent is made from the series as its provider has it. */
export function leavesItsSeries({
  original_left_in: left,
  pending,
}: Pick<CalendarEvent, 'original_left_in' | 'pending'>): boolean {
  return left == null && pending == null;
}

/**
 * What to offer the guests of an event invited by a file, once `written` stands. `row` is
 * what the editor was opened on: what goes to them is made from the series that has it.
 */
export function sendsAfter(
  { part, sent, saved, stood, occurrence }: EventWritten,
  row: CalendarEvent | null,
): InvitationSendOffer<CalendarEvent> | null {
  if (row === null || stood === null) return sendsAfterSave(saved, null);
  switch (part) {
    case 'occurrence': {
      const slot = occurrence && new Date(occurrence).toISOString();
      const zones = { tzid: sent.tzid ?? null, end_tzid: sent.end_tzid ?? null };
      return occurrenceUpdateOffer(saved, stood, isSeriesOccurrence(saved), row, slot, zones);
    }
    case 'of_its_own': {
      // The guests of the series hear of the gap first, once there is one, and then of the
      // event that stands for it.
      const invites = sendsAfterSave(saved, null);
      const hasGuests = row.invites_by_file === true && row.attendees.length > 0;
      const tells = hasGuests && leavesItsSeries(saved);
      return tells ? { event: row, offer: 'update', then: invites } : invites;
    }
    case 'rest':
      return null;
    default:
      return sendsAfterSave(saved, stood);
  }
}
