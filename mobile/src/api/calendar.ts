// Mobile calendar/event api-client: what the calendar screens ask of the host
// (`hostCall`), under the desktop's names so ported logic reads the same.

import {
  coreRule,
  hostCall,
  localizeBirthdayCalendarName,
  type Answered,
  type AttendeeResponse,
  type AttendeeStatus,
  type Calendar,
  type CalendarEvent,
  type EventCreate,
  type EventRecurrence,
  type GuestAnswer,
  type HostCalls,
  type InvitationFile,
  type InvitationReply,
  type InvitationToSend,
  type MailPlan,
  type NewEvent,
  type ReplyOutcome,
} from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';
import i18n from '../../i18n';

export type {
  AttendeeResponse,
  AttendeeStatus,
  Calendar,
  CalendarEvent,
  EventRecurrence,
  NewEvent,
};

// ── Calendars ──────────────────────────────────────────────────────────────

/** All calendars (local + external), a birthday layer named in the UI
 *  language — the same function the desktop wrapper calls; also primes the
 *  Host's route map, so call it before event operations. */
export const listCalendars = async (): Promise<Calendar[]> =>
  (await hostCall('list_calendars', { lang: i18n.language })).map((cal) =>
    localizeBirthdayCalendarName(cal, (key, vars) => i18n.t(key, vars)),
  );

// ── Events ───────────────────────────────────────────────────────────────────

/** What calendars show between two moments, laid out day by day. */
export const calendarWindow = (request: HostCalls['calendar_window']['arguments']) =>
  hostCall('calendar_window', request);

export const getEvents = async (
  request: HostCalls['get_events']['arguments'],
): Promise<CalendarEvent[]> =>
  hostCall('get_events', request);

/** One event by id; `null` when absent. Pass the
 *  owning `calendarId` so an EXTERNAL event resolves via the SWR cache — the
 *  local store has no row for it, so without the route the editor would open
 *  empty (and a save would create a duplicate). Omit/null for a local event. */
export const getEventById = async (
  id: string,
  calendarId: string | null = null,
): Promise<CalendarEvent | null> =>
  hostCall('get_event_by_id', { id, calendar_id: calendarId });

/** Create an event. `request` is the target calendar plus the NewEvent fields
 *  flattened — the desktop create_event payload shape. `use_calendar_defaults`
 *  says the caller made no reminder choice at all (an untouched editor, a
 *  quick-add): a calendar whose default reminders are set to "attach" then
 *  writes them into the new appointment. Leave it off when `reminders` IS the
 *  choice — including an emptied list. With `may_wait` an event its provider
 *  cannot take now comes back as it is shown until it stands there (`pending`). */
export const createEvent = (request: EventCreate): Promise<CalendarEvent> =>
  // The zones go as `request` names them: every caller names its own (the
  // editors, quick add and a series' tail the core's: E1 for a new event;
  // for a tail its series' while it keeps its kind, a new event's where an
  // all-day series gets a time of day, none where it becomes all-day or its
  // calendar stores none; a carved-out occurrence the ones it stood on, E6,
  // T9; a copy and an import the source's, decisions 262 and 136a), so
  // nothing stamps one here. Mirrors the desktop.
  hostCall('create_event', { request });

/** Parse a free-form attendee entry ("Name <email>" or a bare email) into its
 *  name + email via the shared cal-core parser (synchronous). The parser only
 *  splits on the bracket pair — it does NOT validate, so a bare non-email string
 *  comes back whole as `email`; callers do their own email-shape check. */
export const parseAttendee = (entry: string): { name: string | null; email: string } =>
  coreRule('parse_attendee', entry);

// ── RSVP (§7.3) ──────────────────────────────────────────────────────────────

/** The connected account's email for `calendarId` — the RSVP "who am I", used
 *  to tell an attendee from the organizer. `null` for local/iCal calendars and
 *  any provider that can't report an identity (which hides the RSVP affordance). */
export const calendarCurrentUserEmail = async (
  calendarId: string,
): Promise<string | null> => hostCall('calendar_current_user_email', { calendar_id: calendarId });

/** Enter the guests' answers a reply file brought, each at its meeting
 *  (DESIGN-invitation-file.md, stage 6): what became of each, in order.
 *  Mirrors the desktop `applyInvitationReplies`. */
export const applyInvitationReplies = async (
  replies: InvitationReply[],
): Promise<ReplyOutcome[]> =>
  hostCall('apply_invitation_replies', { replies });

/** The answers of a meeting's guests, for a meeting invited by file; none
 *  for any other. `occurrence` is the slot of an occurrence expanded from
 *  its series, whose own kept answers then count. Mirrors the desktop
 *  `invitationGuestAnswers`. */
export const invitationGuestAnswers = async (
  event: CalendarEvent,
  occurrence: string | null,
): Promise<GuestAnswer[]> =>
  hostCall('invitation_guest_answers', { event, occurrence });

/** Write the mails for `event` as files for the mail composer: to its
 *  attendees (or `to`), with the answers going to `replyTo`, and for each
 *  changed occurrence a file of its own to its guests who are no guest of
 *  the series (Toni, 2026-11-29); `cancel` makes it a cancellation, of `occurrence` alone where
 *  given. An occurrence's caller passes its series. The desktop's
 *  `send_invitation_mail` up to the hand-off. */
export const invitationMail = async (
  mail: InvitationToSend,
  replyTo: string,
): Promise<InvitationFile[]> =>
  hostCall('write_invitation_files', {
    mail,
    reply_to: replyTo,
    dir: CalFfi.cacheDirectory(),
  });

/** Who each mail of a send goes to, before anything is written: for the
 *  send screen to name a guest of single occurrences. Mirrors the desktop
 *  `invitationMailPlan`. */
export const invitationMailPlan = async (mail: InvitationToSend): Promise<MailPlan[]> =>
  hostCall('invitation_mail_plan', { mail });

/** Answer an invitation, or one occurrence of a series of them, with `status`; its
 *  organizer is told. Only valid on external meetings somebody else organizes. `seen`
 *  is what you had before you (`seenToAnswer`): it is refused as a conflict where that
 *  takes place at another time by now, or not at all. Mirrors the desktop's
 *  `respondToEvent`. */
export const respondToEvent = async (
  calendarId: string,
  eventId: string,
  status: AttendeeStatus,
  seen: CalendarEvent,
): Promise<Answered> =>
  hostCall('respond_to_event', { calendar_id: calendarId, event_id: eventId, status, seen });

/** Look up attendee availability through the account that owns `calendarId`.
 *  Rejects where it cannot be known (decision 270). `start`/`end` are ISO 8601
 *  strings. */
export const checkAvailability = (
  calendarId: string,
  attendees: string[],
  start: string,
  end: string,
) => hostCall('check_availability', { calendar_id: calendarId, attendees, start, end });
