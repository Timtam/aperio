// The meetings on an event — the mobile twin of the desktop `attach_meeting` /
// `detach_meeting` / `inspect_event_meeting` / `adopt_meeting` /
// `meeting_before_deletion` commands.
// Attach and detach create or remove the meeting bound to the event (one Aperio
// made or adopted); inspect finds a meeting by the event's join link, and adopt
// records such a meeting as the event's own so detach can remove it.
//
// Joining works for ANY meeting through the shared conference detection.

import {
  hostCall,
  noteSavedEvent,
  type AdoptMeetingRequest,
  type AttachedMeeting,
  type AttachMeetingRequest,
  type EventMeeting,
  type EventMeetingInspection,
  type MeetingEvent,
  type MeetingToo,
} from '@aperio/shared';

import type { CalendarEvent } from './calendar';

export type { EventMeetingInspection, Meeting } from '@aperio/shared';

/** Create a meeting for an event, write its link into the event, and record the
 *  binding — one call, because doing the three separately is how an event ends
 *  up linking a meeting nobody can delete. */
export const attachMeeting = async (
  request: AttachMeetingRequest,
): Promise<AttachedMeeting> => {
  const attached = await hostCall('attach_meeting', { request });
  // Writing the link is a save, and it may hand the event back under a new id
  // (Exchange's ChangeKey): whoever holds it by id follows, as after
  // `updateEvent`. Mirrors the desktop.
  noteSavedEvent({ id: request.event_id, calendar_id: request.calendar_id }, attached.event);
  return attached;
};

/** Delete the meeting Aperio created for an event and take its link back out.
 *  What was saved: the event first, then its copies. Nothing when the event had
 *  no meeting of ours. */
export const detachMeeting = async (request: MeetingEvent): Promise<CalendarEvent[]> => {
  const saved = await hostCall('detach_meeting', { request });
  // Taking the link out is a save too; see `attachMeeting`.
  noteSavedEvent({ id: request.event_id, calendar_id: request.calendar_id }, saved[0]);
  return saved;
};

/** Ask about the meeting on an event. Looks it up by the join link, so it
 *  answers for meetings Aperio did not create. */
export const inspectEventMeeting = async (
  request: MeetingEvent,
): Promise<EventMeetingInspection> =>
  hostCall('inspect_event_meeting', { request });

/** Take responsibility for a meeting Aperio did not create, so it can also be
 *  removed. Writes nothing to the event. */
export const adoptMeeting = async (request: AdoptMeetingRequest): Promise<EventMeeting> =>
  hostCall('adopt_meeting', { request });

/** The meeting that could be deleted together with its event, `null` where there is
 *  none. `event_id` is the series' own, or one date's. Asks no provider. */
export const meetingBeforeDeletion = async (request: MeetingEvent): Promise<MeetingToo | null> =>
  hostCall('meeting_before_deletion', { request });
