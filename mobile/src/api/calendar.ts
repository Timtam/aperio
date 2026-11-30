// Mobile calendar/event api-client — the engine-reuse boundary for the
// calendar surface (the Host: local + statically-embedded external adapters).
// Mirrors the desktop's calendar command shapes; each body is JSON passthrough
// over a `CalFfi.*` Host call. The JSON wire is the cal_core/desktop serde
// shape, so payloads match the desktop's Tauri commands exactly.
//
// The composite types (Calendar/CalendarEvent/NewEvent/EventRecurrence) are
// defined here for now — like Account in ./accounts — reusing the leaf types
// already in @aperio/shared. They hoist to @aperio/shared in a consolidation
// pass (so the desktop shares them too), the same path the task types took.

import CalFfi from '../../modules/cal-ffi';
import {
  localizeBirthdayCalendarName,
  noteSavedEvent,
  type Calendar,
  seriesRowsFromHost,
  type SeriesRows,
  type SeriesRowsRequest,
  withCreatedRecurrenceZone,
} from '@aperio/shared';
import i18n from '../../i18n';
import type {
  GuestAnswer,
  InvitationReply,
  MailOccurrence,
  MailPlan,
  OccurrenceCancel,
  Reminder,
  ReplyOutcome,
  SoundConfig,
} from '@aperio/shared';

import { notifyCalendarChanged } from '../state/calendarMutations';
import { scheduleBackgroundPush } from './syncTriggers';

/** RRULE recurrence + UTC EXDATE instants (the cal_core `EventRecurrence`). */
export interface EventRecurrence {
  rrule: string;
  exceptions: string[];
  /** IANA zone of the master DTSTART, when the source carried one; drives
   *  DST-correct expansion in `@aperio/shared` recurrence.ts. */
  tzid?: string | null;
}

/** RSVP state of an attendee, where the provider reports it (read-only). */
export type AttendeeStatus =
  | 'needs-action'
  | 'accepted'
  | 'declined'
  | 'tentative'
  | 'delegated';

export interface AttendeeResponse {
  email: string;
  name?: string | null;
  status: AttendeeStatus;
}

/** A calendar as the Host lists it — generated from
 *  `host_core::wire::CalendarRow`, the same declaration the desktop reads. */
export type { Calendar };

/** A persisted calendar event (the desktop `CalendarEvent` wire shape). */
export interface CalendarEvent {
  id: string;
  calendar_id: string;
  title: string;
  description: string | null;
  location: string | null;
  start: string;
  end: string;
  all_day: boolean;
  recurrence: EventRecurrence | null;
  color_label: string | null;
  /** Read-only native colour; never sent back. */
  color_hex?: string | null;
  reminders: Reminder[];
  sound: SoundConfig | null;
  attendees: string[];
  send_invitations?: boolean;
  /** Transient "this and all following" signal for the next update: when true on
   *  a truncated recurring MASTER, CalDAV/iCloud + Google adapters drop any
   *  RECURRENCE-ID override in the dropped tail so it doesn't ghost. Not
   *  persisted; only the split's update sets it. */
  truncate_tail_overrides?: boolean;
  /** Transient consent on one update: the user agreed that the provider drops
   *  the series' changed occurrences, and deleted ones the adapter cannot
   *  delete again afterwards (decisions 243, 246, 252, 253). Set only on the
   *  write sent again after the question; never on a row that is kept. */
  accepts_exception_loss?: boolean;
  /** Transient signal on one update of a series: every occurrence moved by
   *  this many wall minutes because the user chose another zone for it
   *  (stage 13, 95a; the zone answers' `movedMinutes`). CalDAV moves the
   *  series' changed occurrences with it; other providers ignore it. Set
   *  only on the editor's whole-series write; never on a row that is kept. */
  occurrence_shift_minutes?: number;
  /** Transient result of an update: deleted occurrences of the series that
   *  came back and could not be deleted again (decision 253), as instants. */
  deletions_not_restored?: string[];
  /** Transient result of a move to another calendar: the calendar the
   *  original stayed in, because a busy provider turned its delete away
   *  (decision 277). Set only on the row a move returns. */
  original_left_in?: string;
  created_at: string;
  updated_at: string;
  etag: string | null;
  /** The appointment's iCalendar UID (RFC 5545), where the provider keeps one;
   *  a series' occurrences carry the series'. An import finds by it what the
   *  calendar already holds (DESIGN-file-import.md, I4). Read-only. */
  ical_uid?: string | null;
  organizer?: string | null;
  /** Someone other than the connected account organizes this event, or the
   *  provider cannot confirm that the account does (decision 70a). Read-only;
   *  the editor then offers no "notify attendees". */
  organized_elsewhere?: boolean;
  /** Never the organizer's row (decision 67a). */
  attendee_responses?: AttendeeResponse[];
  /** The event's resource says the SERVER must not send its scheduling
   *  messages (RFC 6638 `SCHEDULE-AGENT=CLIENT` or `NONE`). Read-only. The
   *  calendar's `always_notifies_attendees` is a fact about the calendar;
   *  this is the one fact about the event that can contradict it, so a dialog
   *  promises a message only where one is sent (live round 6). */
  scheduling_silenced?: boolean;
  /** The user sends this meeting's invitations as a file from their own mail
   *  program; the provider keeps the attendees and tells nobody
   *  (DESIGN-invitation-file.md). Read from the provider; absent/false
   *  otherwise. */
  invites_by_file?: boolean;
  /** The meeting is cancelled. Read-only. Cancelled events never fire
   *  reminders and are hidden when "show cancelled events" is off. */
  cancelled?: boolean;
}

/** A new (unsaved) event — the desktop `NewEvent` wire shape. */
export interface NewEvent {
  title: string;
  description: string | null;
  location: string | null;
  start: string;
  end: string;
  all_day: boolean;
  recurrence: EventRecurrence | null;
  color_label: string | null;
  reminders: Reminder[];
  sound: SoundConfig | null;
  attendees: string[];
  send_invitations?: boolean;
  /** For a create derived from an existing event: its organizer and whether
   *  someone else organizes it (`organizerOf`, decision 72a). Never sent to a
   *  provider. */
  organizer?: string | null;
  organized_elsewhere?: boolean;
  /** The iCalendar UID this create asks the provider to keep — an imported
   *  appointment's, from its file. Absent: the provider mints one. Named
   *  apart from `CalendarEvent.ical_uid` on purpose: a create spread from an
   *  existing event (a copy, a split's tail) must never take its UID. */
  uid_to_keep?: string | null;
  /** A meeting someone else organizes, from a file: created as theirs with
   *  `organizer` and the invitees, nobody told, where the calendar keeps
   *  invitations (`Calendar.invitation_import`); the host drops the people
   *  elsewhere. */
  keeps_invitation?: boolean;
  /** The user sends the invitations as a file: the provider tells nobody,
   *  whatever `send_invitations` says (DESIGN-invitation-file.md). */
  invites_by_file?: boolean;
}

export interface CreateCalendarRequest {
  name: string;
  color_label?: string | null;
}

export interface EventRangeRequest {
  calendar_id: string;
  /** RFC-3339 UTC instant. */
  start: string;
  /** RFC-3339 UTC instant. */
  end: string;
}

// ── Calendars ──────────────────────────────────────────────────────────────

/** All calendars (local + external), a birthday layer named in the UI
 *  language — the same function the desktop wrapper calls; also primes the
 *  Host's route map, so call it before event operations. */
export const listCalendars = async (): Promise<Calendar[]> =>
  (JSON.parse(await CalFfi.listCalendarsJson()) as Calendar[]).map((cal) =>
    localizeBirthdayCalendarName(cal, (key, vars) => i18n.t(key, vars)),
  );

export const createCalendar = async (
  request: CreateCalendarRequest,
): Promise<Calendar> => {
  const created = JSON.parse(
    await CalFfi.createCalendarJson(JSON.stringify(request)),
  ) as Calendar;
  scheduleBackgroundPush();
  return created;
};

export const deleteCalendar = async (id: string): Promise<void> => {
  await CalFfi.deleteCalendar(id);
  scheduleBackgroundPush();
};

// ── Events ───────────────────────────────────────────────────────────────────

export const getEvents = async (
  request: EventRangeRequest,
): Promise<CalendarEvent[]> =>
  JSON.parse(await CalFfi.getEventsJson(JSON.stringify(request))) as CalendarEvent[];

/** The cached rows of one series besides its master, whatever their dates, and
 *  how far the cache reaches (decisions 135 and 139) — the desktop's
 *  `get_series_rows`. It rides on the events read so that a native library
 *  older than the app still answers: that one ignores `series_id` and returns
 *  the events of the request's stretch (`seriesRowsFromHost`). */
export const getSeriesRows = async (
  request: SeriesRowsRequest,
): Promise<SeriesRows<CalendarEvent>> =>
  seriesRowsFromHost(
    JSON.parse(await CalFfi.getEventsJson(JSON.stringify(request))) as
      | SeriesRows<CalendarEvent>
      | CalendarEvent[],
  );

/** One event by id; `null` when absent (the Host returns JSON `null`). Pass the
 *  owning `calendarId` so an EXTERNAL event resolves via the SWR cache — the
 *  local store has no row for it, so without the route the editor would open
 *  empty (and a save would create a duplicate). Omit/null for a local event. */
export const getEventById = async (
  id: string,
  calendarId: string | null = null,
): Promise<CalendarEvent | null> =>
  JSON.parse(await CalFfi.getEventByIdJson(id, calendarId)) as CalendarEvent | null;

/** Create an event. `request` is the target calendar plus the NewEvent fields
 *  flattened — the desktop create_event payload shape. `use_calendar_defaults`
 *  says the caller made no reminder choice at all (an untouched editor, a
 *  quick-add): a calendar whose default reminders are set to "attach" then
 *  writes them into the new appointment. Leave it off when `reminders` IS the
 *  choice — including an emptied list. */
export const createEvent = async (
  request: { calendar_id: string; use_calendar_defaults?: boolean } & NewEvent,
  opts: { preserveRecurrenceZone?: boolean } = {},
): Promise<CalendarEvent> => {
  // Stamp the device's local zone onto a brand-new timed recurring rule so it
  // expands DST-correctly (parity with zoned CalDAV series); no-op otherwise.
  //
  // `preserveRecurrenceZone` skips that defaulting: a series-SPLIT tail ("edit
  // this and all following") is a CONTINUATION, not a fresh series, so it must
  // keep the master's zone VERBATIM — including a floating (null) zone. The
  // truncated head (updateEvent, never stamped) and this tail then expand
  // identically, so untouched occurrences never drift an hour across a DST
  // boundary; stamping only the tail would diverge the two halves.
  // A copy of a series passes it too: it keeps the source's zone, or none
  // (decision 262).
  let json: string;
  try {
    json = await CalFfi.createEventJson(
      JSON.stringify({
        ...request,
        recurrence: opts.preserveRecurrenceZone
          ? request.recurrence
          : withCreatedRecurrenceZone(request.recurrence, request.all_day),
      }),
    );
  } catch (err) {
    // A create that failed may still have written: a new series taken back
    // again, or one that may stand (decisions 203, 210). The host invalidated
    // its calendar; the views read it again. Mirrors the desktop.
    notifyCalendarChanged();
    throw err;
  }
  const created = JSON.parse(json) as CalendarEvent;
  scheduleBackgroundPush();
  notifyCalendarChanged();
  return created;
};

/**
 * Full-overwrite update; the event's `calendar_id` selects the route.
 * `previousCalendarId` is the calendar the editor loaded the event FROM — pass
 * it when the calendar picker may have changed so the bridge can detect a
 * cross-calendar MOVE (create-on-target + best-effort-delete-from-source);
 * without it a move to an external target would PUT to a non-existent resource
 * and fail with 412. Returns the resulting event (a cross-adapter move returns
 * the freshly-created event at the target, with a new id).
 */
export const updateEvent = async (
  event: CalendarEvent,
  previousCalendarId: string | null = null,
): Promise<CalendarEvent> => {
  let json: string;
  try {
    json = await CalFfi.updateEventJson(JSON.stringify(event), previousCalendarId);
  } catch (err) {
    // A move is a create at the target first, and one that failed may still
    // have written there (decisions 203, 210), as in `createEvent`.
    if (previousCalendarId !== null && previousCalendarId !== event.calendar_id) {
      notifyCalendarChanged();
    }
    throw err;
  }
  const updated = JSON.parse(json) as CalendarEvent;
  // A provider may hand the event back under a new id (Exchange folds its
  // ChangeKey into it), a move under a new calendar: whoever holds it by id
  // follows. Mirrors the desktop.
  noteSavedEvent(event, updated, previousCalendarId);
  scheduleBackgroundPush();
  notifyCalendarChanged();
  return updated;
};

export const deleteEvent = async (
  id: string,
  calendarId: string | null = null,
  sendCancellations: boolean | null = null,
): Promise<void> => {
  await CalFfi.deleteEvent(id, calendarId, sendCancellations);
  scheduleBackgroundPush();
  notifyCalendarChanged();
};

/** Exclude ONE occurrence of a recurring event — append `occurrence` (its
 *  RFC-3339 instant) to the series master's EXDATE so the expansion engine skips
 *  it (the "delete / edit this occurrence only" flow). `calendarId` routes
 *  (null → local). A local change syncs (EventUpdated). */
export const addEventExdate = async (
  id: string,
  occurrence: string,
  calendarId: string | null = null,
  sendCancellations = false,
): Promise<void> => {
  await CalFfi.addEventExdateJson(id, occurrence, calendarId, sendCancellations);
  scheduleBackgroundPush();
  notifyCalendarChanged();
};

/** Parse a free-form attendee entry ("Name <email>" or a bare email) into its
 *  name + email via the shared cal-core parser (synchronous). The parser only
 *  splits on the bracket pair — it does NOT validate, so a bare non-email string
 *  comes back whole as `email`; callers do their own email-shape check. */
export const parseAttendee = (entry: string): { name: string | null; email: string } =>
  CalFfi.parseAttendee(entry);

// ── RSVP (§7.3) ──────────────────────────────────────────────────────────────

/** The connected account's email for `calendarId` — the RSVP "who am I", used
 *  to tell an attendee from the organizer. `null` for local/iCal calendars and
 *  any provider that can't report an identity (which hides the RSVP affordance). */
export const calendarCurrentUserEmail = async (
  calendarId: string,
): Promise<string | null> => CalFfi.calendarCurrentUserEmail(calendarId);

/** The file written for an invitation sent as a file, and who it goes to: what
 *  the mail composer gets (DESIGN-invitation-file.md, stage 5). */
export interface InvitationMailFile {
  /** A filesystem path under the app's cache folder. */
  path: string;
  /** `invite.ics`, or `cancel.ics` for a cancellation. */
  file_name: string;
  mime_type: string;
  /** The entries with a mail address, as the event keeps them. */
  recipients: { name: string | null; address: string }[];
  /** The occurrences it is limited to; empty for the whole appointment. */
  occurrences: MailOccurrence[];
  /** Whether it cancels: an update also cancels what it cut off to its own
   *  guests. */
  cancel?: boolean;
  /** The changed occurrences its series leaves out: its guests were taken
   *  off them. */
  left_out?: MailOccurrence[];
}

/** Enter the guests' answers a reply file brought, each at its meeting
 *  (DESIGN-invitation-file.md, stage 6): what became of each, in order.
 *  Mirrors the desktop `applyInvitationReplies`. */
export const applyInvitationReplies = async (
  replies: InvitationReply[],
): Promise<ReplyOutcome[]> =>
  JSON.parse(await CalFfi.applyInvitationRepliesJson(JSON.stringify(replies))) as ReplyOutcome[];

/** The answers of a meeting's guests, for a meeting invited by file; none
 *  for any other. `occurrence` is the slot of an occurrence expanded from
 *  its series, whose own kept answers then count. Mirrors the desktop
 *  `invitationGuestAnswers`. */
export const invitationGuestAnswers = async (
  event: CalendarEvent,
  occurrence: string | null,
): Promise<GuestAnswer[]> =>
  JSON.parse(
    await CalFfi.invitationGuestAnswersJson(JSON.stringify(event), occurrence),
  ) as GuestAnswer[];

/** Write the mails for `event` as files for the mail composer: to its
 *  attendees (or `to`), with the answers going to `replyTo`, and for each
 *  changed occurrence a file of its own to its guests who are no guest of
 *  the series (Toni, 2026-11-29); `cancel` makes it a cancellation, of `occurrence` alone where
 *  given. An occurrence's caller passes its series. The desktop's
 *  `send_invitation_mail` up to the hand-off. */
export const invitationMail = async (args: {
  event: CalendarEvent;
  replyTo: string;
  to?: string[];
  cancel?: boolean;
  occurrence?: OccurrenceCancel<CalendarEvent>;
  /** Changed occurrences a delete or a cut took, read before it. */
  gone?: CalendarEvent[];
}): Promise<InvitationMailFile[]> =>
  JSON.parse(
    await CalFfi.invitationMailJson(
      JSON.stringify({
        event: args.event,
        reply_to: args.replyTo,
        to: args.to ?? null,
        cancel: args.cancel ?? false,
        occurrence: args.occurrence ?? null,
        gone: args.gone ?? [],
      }),
    ),
  ) as InvitationMailFile[];

/** Who each mail of a send goes to, before anything is written: for the
 *  send screen to name a guest of single occurrences. Mirrors the desktop
 *  `invitationMailPlan`. */
export const invitationMailPlan = async (args: {
  event: CalendarEvent;
  to?: string[];
  cancel?: boolean;
  occurrence?: OccurrenceCancel<CalendarEvent>;
  gone?: CalendarEvent[];
}): Promise<MailPlan[]> =>
  JSON.parse(
    await CalFfi.invitationMailJson(
      JSON.stringify({
        event: args.event,
        to: args.to ?? null,
        cancel: args.cancel ?? false,
        occurrence: args.occurrence ?? null,
        gone: args.gone ?? [],
        plan_only: true,
      }),
    ),
  ) as MailPlan[];

/** The changed occurrences of the series `event`, read as a send reads
 *  them: from the provider wherever the cache is not known to be whole. A
 *  delete or a cut reads them before it (`gone`). Mirrors the desktop
 *  `invitationSeriesRows`. */
export const invitationSeriesRows = async (event: CalendarEvent): Promise<CalendarEvent[]> =>
  JSON.parse(
    await CalFfi.invitationMailJson(JSON.stringify({ event, rows_only: true })),
  ) as CalendarEvent[];

/** RSVP to an invitation: set the connected user's participation `status` on the
 *  meeting. `sendResponse` also emails the reply to the organizer on a
 *  scheduling-capable provider. Only valid on external, non-organizer meetings
 *  (local/unroutable reject). The Host invalidates the event cache, so a refetch
 *  reflects the new status. External-only, so no local sync push is triggered. */
export const respondToEvent = async (
  calendarId: string,
  eventId: string,
  status: AttendeeStatus,
  sendResponse: boolean,
): Promise<void> => {
  await CalFfi.respondToEvent(calendarId, eventId, status, sendResponse);
};

/** One attendee's busy blocks within the queried window (the cal_core `FreeBusy`
 *  wire shape). An empty `slots` array means "no known conflicts" (or the
 *  provider couldn't answer). */
export interface FreeBusySlot {
  /** RFC-3339 UTC instant. */
  start: string;
  end: string;
}
export interface FreeBusy {
  email: string;
  slots: FreeBusySlot[];
}

/** Attendee availability for `emails` over `[rangeStart, rangeEnd]` (RFC-3339)
 *  through the account that owns `calendarId`. Best-effort: returns `[]` for a
 *  local calendar or a provider that can't answer; a busy provider rejects
 *  (decision 270), and the editor says the check could not be made, never
 *  "all free". */
export const queryFreeBusy = async (
  calendarId: string,
  emails: string[],
  rangeStart: string,
  rangeEnd: string,
): Promise<FreeBusy[]> =>
  JSON.parse(
    await CalFfi.queryFreeBusyJson(
      JSON.stringify({
        calendar_id: calendarId,
        emails,
        range_start: rangeStart,
        range_end: rangeEnd,
      }),
    ),
  ) as FreeBusy[];
