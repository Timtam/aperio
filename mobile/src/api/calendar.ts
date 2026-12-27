// Mobile calendar/event api-client — the engine-reuse boundary for the
// calendar surface (the Host: local + statically-embedded external adapters).
// Mirrors the desktop's calendar command shapes; each body is JSON passthrough
// over a `CalFfi.*` Host call. The JSON wire is the cal_core/desktop serde
// shape, so payloads match the desktop's Tauri commands exactly.
//
// The event types (CalendarEvent/NewEvent/EventRecurrence) are generated
// from cal_core into @aperio/shared, which the desktop reads too.

import CalFfi from '../../modules/cal-ffi';
import {
  type DetachOccurrence,
  localizeBirthdayCalendarName,
  noteSavedEvent,
  type EventSaveOptions,
  type Calendar,
  type NewEvent,
  type SavedBy,
  type SeriesRows,
  type SeriesRowsRequest,
  type SeriesSplit,
  type SeriesSplitOutcome,
  type WholeSeries,
} from '@aperio/shared';
import i18n from '../../i18n';
import type {
  Answered,
  AttendeeResponse,
  AttendeeStatus,
  CalendarEvent,
  EventRecurrence,
  GuestAnswer,
  InvitationReply,
  MailOccurrence,
  MailPlan,
  OccurrenceCancel,
  ReplyOutcome,
} from '@aperio/shared';

import { notifyCalendarChanged } from '../state/calendarMutations';
import { scheduleBackgroundPush } from './syncTriggers';

/** The event shapes, generated from `cal_core` — the same declarations the
 *  desktop reads. A calendar as the Host lists it comes from
 *  `host_core::wire::CalendarRow`. */
export type {
  AttendeeResponse,
  AttendeeStatus,
  Calendar,
  CalendarEvent,
  EventRecurrence,
  NewEvent,
};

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
 *  `get_series_rows`, read through the events read with a `series_id`. */
export const getSeriesRows = async ({
  calendar_id,
  series_id,
}: SeriesRowsRequest): Promise<SeriesRows<CalendarEvent>> =>
  JSON.parse(
    await CalFfi.getEventsJson(JSON.stringify({ calendar_id, series_id })),
  ) as SeriesRows<CalendarEvent>;

/** A series to be written anew — moved to another calendar or copied — with
 *  every changed occurrence, under the id `event` has. `live` asks the provider
 *  even where the cache is complete: for a move, whose original goes. `movesTo`
 *  names the calendar such a move goes to: where the provider cannot be asked
 *  and the move can wait, the series comes as Aperio last read it (`as_kept`).
 *  Rejects where it cannot be read whole. The desktop's `get_whole_series`. */
export const getWholeSeries = async (
  event: CalendarEvent,
  live: boolean,
  movesTo?: string,
): Promise<WholeSeries<CalendarEvent>> =>
  JSON.parse(
    await CalFfi.wholeSeriesJson(JSON.stringify({ event, live, moves_to: movesTo })),
  ) as WholeSeries<CalendarEvent>;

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
 *  choice — including an emptied list. With `may_wait` an event its provider
 *  cannot take now comes back as it is shown until it stands there (`pending`). */
export const createEvent = async (
  request: {
    calendar_id: string;
    use_calendar_defaults?: boolean;
    may_wait?: boolean;
    /** Who asks for it; you, where nothing else is said. */
    by?: SavedBy;
    /** The id of a request that may come again: it creates no second event. */
    request?: string;
  } & NewEvent,
): Promise<CalendarEvent> => {
  // The zones go as `request` names them: every caller names its own (the
  // editors, quick add and a series' tail the core's: E1 for a new event;
  // for a tail its series' while it keeps its kind, a new event's where an
  // all-day series gets a time of day, none where it becomes all-day or its
  // calendar stores none; a carved-out occurrence the ones it stood on, E6,
  // T9; a copy and an import the source's, decisions 262 and 136a), so
  // nothing stamps one here. Mirrors the desktop.
  let json: string;
  try {
    json = await CalFfi.createEventJson(JSON.stringify(request));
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
 *
 * `changed` are the changed occurrences a series brings into a calendar that
 * takes them with it (`PreparedAnew.changed`, `SavedMove.changed`). `before` is
 * the event as an editor opened it: where somebody else has changed it since,
 * the core keeps both changes unless they are of the same thing. Mirrors the
 * desktop.
 */
export const updateEvent = async (
  event: CalendarEvent,
  previousCalendarId: string | null = null,
  { changed = [], before, mayWait, asKept }: EventSaveOptions<CalendarEvent> = {},
): Promise<CalendarEvent> => {
  const request = {
    ...event,
    ...(before ? { before } : {}),
    ...(changed.length > 0 ? { changed_occurrences: changed } : {}),
    ...(mayWait ? { may_wait: true } : {}),
    ...(asKept ? { as_kept: true } : {}),
  };
  let json: string;
  try {
    json = await CalFfi.updateEventJson(JSON.stringify(request), previousCalendarId);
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

/** Delete an event. With `mayWait` an event comes back where its provider cannot
 *  take the deletion now: it is kept on this device, and the event stays shown
 *  until the deletion has arrived. Mirrors the desktop's `deleteEventById`. */
export const deleteEvent = async (
  id: string,
  calendarId: string | null = null,
  sendCancellations: boolean | null = null,
  {
    mayWait = false,
    withMeeting = false,
  }: { mayWait?: boolean; withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> => {
  const shown = await CalFfi.deleteEventJson(
    id,
    calendarId,
    sendCancellations,
    withMeeting,
    mayWait,
  );
  scheduleBackgroundPush();
  notifyCalendarChanged();
  return shown == null ? null : (JSON.parse(shown) as CalendarEvent);
};

/** Exclude ONE occurrence of a recurring event — append `occurrence` (its
 *  RFC-3339 instant) to the series master's EXDATE so the expansion engine skips
 *  it (the "delete / edit this occurrence only" flow). `calendarId` routes (a
 *  calendar no account claims is local). A local change syncs (EventUpdated).
 *  With `mayWait` the occurrence comes back where its deletion waits, as an event
 *  does from `deleteEvent`; `withMeeting` deletes a meeting of its own with it. */
export const addEventExdate = async (
  id: string,
  occurrence: string,
  calendarId: string,
  sendCancellations = false,
  { mayWait = false, withMeeting = false }: { mayWait?: boolean; withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> => {
  const shown = await CalFfi.addEventExdateJson(
    id,
    occurrence,
    calendarId,
    sendCancellations,
    withMeeting,
    mayWait,
  );
  scheduleBackgroundPush();
  notifyCalendarChanged();
  return shown == null ? null : (JSON.parse(shown) as CalendarEvent);
};

/** One occurrence of a series becomes an event of its own: created first, then its slot
 *  leaves the series. Resolves once the event stands; `original_left_in` says that the
 *  slot is still there (`detachedOccurrenceKeptSentence`), `pending` that the event waits
 *  and its slot with it. Mirrors the desktop. */
export const detachOccurrence = async (detach: DetachOccurrence): Promise<CalendarEvent> => {
  try {
    return JSON.parse(await CalFfi.detachOccurrenceJson(JSON.stringify(detach))) as CalendarEvent;
  } finally {
    // One that failed may still stand.
    scheduleBackgroundPush();
    notifyCalendarChanged();
  }
};

/** "This and all following": the new series is created, then the old one ends ahead of it.
 *  Resolves also where that failed halfway (`splitSaid`); it rejects where nothing was
 *  written. Mirrors the desktop. */
export const splitSeries = async (split: SeriesSplit): Promise<SeriesSplitOutcome> => {
  try {
    const json = await CalFfi.splitSeriesJson(JSON.stringify(split));
    const outcome = JSON.parse(json) as SeriesSplitOutcome;
    // The cut may give the old series a new id, as any save of it.
    if (outcome.cut === 'done') noteSavedEvent(split.opened, outcome.head);
    return outcome;
  } finally {
    scheduleBackgroundPush();
    notifyCalendarChanged();
  }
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

/** The address of `calendarId`'s account offered among the reply addresses of
 *  an invitation sent as a file: an account waiting out a wait its provider
 *  named answers the address noted last, and is asked only where none is known
 *  (stage 1b-1b-5a). Mirrors the desktop's `ownAddressSuggestion`. */
export const ownAddressSuggestion = async (calendarId: string): Promise<string | null> =>
  CalFfi.ownAddressSuggestion(calendarId);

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

/** Answer an invitation, or one occurrence of a series of them, with `status`; its
 *  organizer is told. Only valid on external meetings somebody else organizes. `seen`
 *  is what you had before you (`seenToAnswer`): it is refused as a conflict where that
 *  takes place at another time by now, or not at all. External-only, so no local
 *  sync push is triggered. Mirrors the desktop's `respondToEvent`. */
export const respondToEvent = async (
  calendarId: string,
  eventId: string,
  status: AttendeeStatus,
  seen: CalendarEvent,
): Promise<Answered> => {
  return JSON.parse(
    await CalFfi.respondToEventJson(calendarId, eventId, status, JSON.stringify(seen)),
  ) as Answered;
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
