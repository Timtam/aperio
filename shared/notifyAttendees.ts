/**
 * What an editor, a move or a deletion says of an event's guests: who tells them,
 * and whose event it is. The rules are the core's (`cal_core::attendee_notice`).
 */

import { coreRule } from './core';
import type { AttendeeNotice } from './generated/AttendeeNotice';
import type { Message } from './generated/Message';
import type { NoticeCalendar } from './generated/NoticeCalendar';
import type { NoticeEvent } from './generated/NoticeEvent';

export type { AttendeeNotice, NoticeCalendar, NoticeEvent };

type Of<T> = T | null | undefined;

/** What the core reads of a calendar's row, rather than the whole row. */
const calendarFacts = (calendar: Of<NoticeCalendar>): NoticeCalendar | null =>
  calendar
    ? {
        supports_scheduling: calendar.supports_scheduling,
        always_notifies_attendees: calendar.always_notifies_attendees,
        invitations_reply_only: calendar.invitations_reply_only,
        notifier_name: calendar.notifier_name,
      }
    : null;

/** What the core reads of an event. */
const eventFacts = (event: NoticeEvent): NoticeEvent => ({
  title: event.title,
  attendees: event.attendees,
  organized_elsewhere: event.organized_elsewhere,
  scheduling_silenced: event.scheduling_silenced,
  invites_by_file: event.invites_by_file,
});

/** Who tells the guests an editor holds now. `original` is the event as it was
 *  opened, `null` for a new one; `byFile` the way the save takes
 *  (`savesInvitesByFile`). */
export function attendeeNotice(input: {
  calendar: Of<NoticeCalendar>;
  attendees: string[];
  original: NoticeEvent | null;
  byFile?: boolean;
}): AttendeeNotice {
  const { calendar, attendees, original, byFile = false } = input;
  return coreRule(
    'attendee_notice',
    calendarFacts(calendar),
    attendees,
    original && eventFacts(original),
    byFile,
  );
}

/** Whether a save asks the provider to notify: always where the provider
 *  does so anyway, and where it offers the choice, as the user chose. */
export function sendsInvitations(notice: AttendeeNotice, chosen: boolean): boolean {
  return notice === 'always' || (notice === 'offer' && chosen);
}

/** Who tells the guests that `event` is deleted. */
export function cancellationNotice(
  calendar: Of<NoticeCalendar>,
  event: NoticeEvent,
): AttendeeNotice {
  return attendeeNotice({
    calendar,
    attendees: event.attendees ?? [],
    original: event,
    byFile: event.invites_by_file,
  });
}

/** What an editor says of who tells the guests, or that nobody does; `null` where there
 *  is a choice, or nobody to tell. */
export const changeNoticeWords = (
  calendar: Of<NoticeCalendar>,
  notice: AttendeeNotice,
): Message | null => coreRule('change_notice_words', calendarFacts(calendar), notice);

/** Whether the provider keeps `event` as somebody else's (77a): the editors show it
 *  read-only apart from the answer and the reminders. */
export const invitationLocked = (calendar: Of<NoticeCalendar>, event: Of<NoticeEvent>): boolean =>
  event != null && coreRule('invitation_locked', calendarFacts(calendar), eventFacts(event));

/** The question before somebody else's meeting leaves `calendar`; `null` where nothing
 *  needs asking, as before a copy. */
export const invitationMoveQuestion = (
  calendar: Of<NoticeCalendar>,
  event: NoticeEvent,
  mode: 'move' | 'copy' = 'move',
): Message | null =>
  mode === 'move'
    ? coreRule('invitation_move_question', calendarFacts(calendar), eventFacts(event))
    : null;
