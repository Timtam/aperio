/**
 * What the editors and the delete dialogs say or ask about telling a
 * meeting's attendees (decisions 70a, 74a, 76a, 80a).
 *
 * - `'none'`: there is nobody to tell, or only the organizer could: the
 *   calendar does not schedule server-side, someone else organizes the event
 *   (`organized_elsewhere`), or nobody is invited now nor was when the event
 *   was opened.
 * - `'offer'`: the provider can save silently, so the user chooses ("Notify
 *   attendees", "Remove without notifying").
 * - `'always'`: the provider mails the attendees about every saved change and
 *   about a deletion (`always_notifies_attendees`: iCloud and other RFC 6638
 *   servers, Microsoft 365). No choice is offered that the provider would not
 *   keep; a sentence says who informs them ([`notifierSentence`]).
 * - `'silent'`: the EVENT says the server must not send its scheduling
 *   messages (`scheduling_silenced`, RFC 6638 `SCHEDULE-AGENT`), so nobody is
 *   told whatever the calendar can do. Measured in live round 6: an
 *   invitation imported from a `.ics` file carries that marker, and iCloud
 *   sent neither a reply nor a cancellation. A sentence says so, because a
 *   missing sentence would read as "nothing worth mentioning".
 * - `'byFile'`: the user sends this meeting's invitations as a file from
 *   their own mail program (DESIGN-invitation-file.md): the provider tells
 *   nobody, and neither a switch nor a sentence about it is shown — the
 *   editor's choice of way says it, and Aperio offers the file itself.
 *
 * The host applies the same rules again before it writes
 * (`cal_core::attendee::guard_update`), so these decide what a dialog shows,
 * and whether it asks the host to send.
 *
 * Typed structurally, so the desktop and the mobile shapes both fit.
 */
export type AttendeeNotice = 'none' | 'offer' | 'always' | 'silent' | 'byFile';

/** The calendar capabilities these rules read (`host_core::wire::CalendarRow`). */
export interface NoticeCalendar {
  supports_scheduling?: boolean;
  always_notifies_attendees?: boolean;
  invitations_reply_only?: boolean;
  notifier_name?: string | null;
}

/** The parts of an event these rules read. */
export interface NoticeEvent {
  attendees?: readonly string[] | null;
  organized_elsewhere?: boolean;
  /** The event's own resource forbids the server to send (RFC 6638
   *  `SCHEDULE-AGENT`); the calendar's own capability then does not apply. */
  scheduling_silenced?: boolean;
  /** The user sends the invitations as a file; the provider tells nobody. */
  invites_by_file?: boolean;
}

/** The notice an editor shows for the attendees it holds now. `original`
 *  is the event as it was opened (`null` for a new one): an invitee the edit
 *  removed may still be told (74a). `byFile` is the way the save takes
 *  (`savesInvitesByFile`): the user sends the invitations as a file. */
export function attendeeNotice(input: {
  calendar: NoticeCalendar | null | undefined;
  attendees: readonly string[];
  original: NoticeEvent | null;
  byFile?: boolean;
}): AttendeeNotice {
  const { calendar, attendees, original, byFile } = input;
  if (original?.organized_elsewhere === true) return 'none';
  const someoneToTell = attendees.length > 0 || (original?.attendees?.length ?? 0) > 0;
  if (!someoneToTell) return 'none';
  // The user's own way overrules whatever the provider would do: it tells
  // nobody, and a calendar that never would (a local one) is no different.
  if (byFile === true) return 'byFile';
  if (!calendar?.supports_scheduling) return 'none';
  // The event overrules the calendar, never the other way round: a server
  // told to stay out of this event's scheduling sends nothing, so neither
  // "the server informs them" nor a switch that asks it to would be true.
  if (original?.scheduling_silenced === true) return 'silent';
  return calendar.always_notifies_attendees === true ? 'always' : 'offer';
}

/** Whether a save asks the provider to notify: always where the provider
 *  does so anyway, and where it offers the choice, as the user chose. */
export function sendsInvitations(notice: AttendeeNotice, chosen: boolean): boolean {
  return notice === 'always' || (notice === 'offer' && chosen);
}

/** The notice a delete shows: a meeting the account organizes, with
 *  invitees, on a calendar that schedules server-side. The same rule as
 *  [`attendeeNotice`], for the event as it stands. */
export function cancellationNotice(
  calendar: NoticeCalendar | null | undefined,
  event: NoticeEvent | null | undefined,
): AttendeeNotice {
  return attendeeNotice({
    calendar,
    attendees: event?.attendees ?? [],
    original: event ?? null,
    byFile: event?.invites_by_file === true,
  });
}

/** The i18n key and values of the sentence that says who informs the
 *  attendees, for a change (`'change'`) or a cancellation. Names the service
 *  when the adapter knows it (`notifier_name`), else "the calendar server". */
export function notifierSentence(
  calendar: NoticeCalendar | null | undefined,
  what: 'change' | 'cancellation',
): { key: string; values: Record<string, string> } {
  const base =
    what === 'change' ? 'dialogs.event.fields.notifyAlways' : 'dialogs.deleteScope.notifyAlways';
  const service = calendar?.notifier_name?.trim();
  return service ? { key: `${base}Named`, values: { service } } : { key: base, values: {} };
}

/**
 * The sentence for an event the server may not send for (`'silent'`): nobody
 * is told. The change sentence names the service where the adapter knows it,
 * because "not through iCloud" says which door stayed shut; the cancellation
 * sentence names nobody, because there is nothing to name.
 */
export function silentSentence(
  calendar: NoticeCalendar | null | undefined,
  what: 'change' | 'cancellation',
): { key: string; values: Record<string, string> } {
  if (what === 'cancellation') {
    // NOT `deleteScope.notifySilent` — that key is the BUTTON that removes
    // without notifying, on a provider that offers the choice.
    return { key: 'dialogs.deleteScope.attendeesNotTold', values: {} };
  }
  const service = calendar?.notifier_name?.trim();
  return service
    ? { key: 'dialogs.event.fields.notifySilentNamed', values: { service } }
    : { key: 'dialogs.event.fields.notifySilent', values: {} };
}

/**
 * Whether an event is an invitation the provider keeps read-only: someone
 * else organizes it, and the provider takes only this account's own reply and
 * reminders (decision 77a, `cal_core::invitation::invitation_locked`).
 *
 * The editors then show it read-only apart from those, instead of offering
 * edits the server would refuse. Both answers come from the adapter, so
 * nothing is guessed from addresses here.
 */
export function invitationLocked(
  calendar: NoticeCalendar | null | undefined,
  event: NoticeEvent | null | undefined,
): boolean {
  return calendar?.invitations_reply_only === true && event?.organized_elsewhere === true;
}

/**
 * The question before moving someone else's meeting to another calendar, or
 * `null` where nothing needs asking: a move of an invitation is a copy and a
 * delete (81b), so the organizer gets a decline — none where `SCHEDULE-AGENT`
 * keeps the server out (decision 98) — and the copy has nobody invited.
 * Asked rather than said in a sentence, which is easily read past (Toni,
 * 2026-11-30: "Einladung verschieben"). `calendar` is the one the meeting is
 * stored in; a copy asks nothing. Callers ask only for another calendar.
 */
export function invitationMoveQuestion(
  calendar: NoticeCalendar | null | undefined,
  event: (NoticeEvent & { title?: string }) | null | undefined,
  mode: 'move' | 'copy' = 'move',
): { key: string; values: Record<string, string> } | null {
  if (mode !== 'move' || !invitationLocked(calendar, event)) return null;
  const values = { title: event?.title ?? '' };
  return event?.scheduling_silenced === true
    ? { key: 'dialogs.moveCopy.invitationMoveQuestionSilent', values }
    : { key: 'dialogs.moveCopy.invitationMoveQuestion', values };
}

/**
 * The sentence a delete of such an invitation adds (decision 83b): removing
 * the account's copy tells the organizer it is declined.
 *
 * Shaped like [`notifierSentence`], so every dialog appends it the same way.
 */
export function declineSentence(event?: NoticeEvent | null): {
  key: string;
  values: Record<string, string>;
} {
  // The same measurement, from the other side: with `SCHEDULE-AGENT` telling
  // the server to stay out, deleting the copy declines nothing — the
  // organizer hears nothing at all (live round 6, decision 98).
  return event?.scheduling_silenced === true
    ? { key: 'dialogs.deleteScope.organizerNotTold', values: {} }
    : { key: 'dialogs.deleteScope.organizerGetsDecline', values: {} };
}
