// Meetings Aperio itself created — the mobile twin of the desktop
// `attach_meeting` / `detach_meeting` / `event_meeting` commands.
//
// Joining works for ANY meeting through the shared conference detection; this
// is about the ones Aperio owns and can therefore take back down.

import { noteSavedEvent } from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';

import type { CalendarEvent } from './calendar';

/** A meeting on the provider side. */
export interface Meeting {
  id: string;
  join_url: string;
  title: string;
  start_time: string | null;
  end_time: string | null;
  password: string | null;
}

/** The record that Aperio created a meeting for a given event.
 *
 *  Host-local: it names the provider-side meeting this device can still delete.
 *  An event carrying someone else's link has no binding, which is why the
 *  editor offers Join but not Remove for it. */
export interface EventMeetingBinding {
  event_id: string;
  account_id: string;
  meeting_id: string;
  join_url: string;
  created_at: string;
}

/** Create a meeting for an event, write its link into the event, and record the
 *  binding — one call, because doing the three separately is how an event ends
 *  up linking a meeting nobody can delete. */
export const attachMeeting = async (request: {
  event_id: string;
  calendar_id: string;
  account_id: string;
  /** Link the account's permanent room instead of minting a meeting. */
  use_personal_room?: boolean;
  /**
   * Which language the join block is written in. Frozen into the event, so it
   * is decided per meeting rather than followed from the UI.
   */
  invitation_lang?: string;
}): Promise<{ event: CalendarEvent; meeting: Meeting }> => {
  const attached = JSON.parse(await CalFfi.attachMeetingJson(JSON.stringify(request))) as {
    event: CalendarEvent;
    meeting: Meeting;
  };
  // Writing the link is a save, and it may hand the event back under a new id
  // (Exchange's ChangeKey): whoever holds it by id follows, as after
  // `updateEvent`. Mirrors the desktop.
  noteSavedEvent({ id: request.event_id, calendar_id: request.calendar_id }, attached?.event);
  return attached;
};

/** Delete the meeting Aperio created for an event and take its link back out.
 *  `null` when the event had no meeting of ours. */
export const detachMeeting = async (request: {
  event_id: string;
  calendar_id: string;
}): Promise<CalendarEvent | null> => {
  const saved = JSON.parse(
    await CalFfi.detachMeetingJson(JSON.stringify(request)),
  ) as CalendarEvent | null;
  // Taking the link out is a save too; see `attachMeeting`.
  noteSavedEvent({ id: request.event_id, calendar_id: request.calendar_id }, saved);
  return saved;
};

/** The meeting Aperio created for this event, if any. */
export const eventMeeting = async (
  eventId: string,
  calendarId?: string,
): Promise<EventMeetingBinding | null> =>
  JSON.parse(
    // The calendar lets a group answer: a meeting hangs on exactly one event,
    // and which one is a coincidence of the moment it was attached.
    await CalFfi.eventMeetingJson(eventId, calendarId ?? null),
  ) as EventMeetingBinding | null;

/** One person the provider lists on a meeting. */
export interface MeetingInvitee {
  email: string;
  display_name: string | null;
  co_host: boolean;
}

/** Everything known about an event's meeting, in one answer. */
export interface EventMeetingInspection {
  binding: EventMeetingBinding | null;
  meeting: (Meeting & { invitees?: MeetingInvitee[] }) | null;
  account_id: string | null;
}

/** Ask about the meeting on an event. Looks it up by the join link, so it
 *  answers for meetings Aperio did not create. */
export const inspectEventMeeting = async (request: {
  event_id: string;
  calendar_id: string;
}): Promise<EventMeetingInspection> =>
  JSON.parse(
    await CalFfi.inspectEventMeetingJson(JSON.stringify(request)),
  ) as EventMeetingInspection;

/** Take responsibility for a meeting Aperio did not create, so it can also be
 *  removed. Writes nothing to the event. */
export const adoptMeeting = async (request: {
  event_id: string;
  account_id: string;
  meeting_id: string;
  join_url: string;
}): Promise<EventMeetingBinding> =>
  JSON.parse(
    await CalFfi.adoptMeetingJson(JSON.stringify(request)),
  ) as EventMeetingBinding;
