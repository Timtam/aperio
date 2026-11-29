/**
 * Who sends a meeting's invitations (DESIGN-invitation-file.md, E1, E5, E6):
 * the calendar's provider, or the user, as a file from their own mail
 * program.
 *
 * A calendar offers what its adapter says it can do: `supports_scheduling`
 * for the provider, `invites_by_file` for the file. A local calendar offers
 * only the file, as nothing there mails anyone; Microsoft 365 only the
 * provider, as Graph always mails the attendees. Someone else's meeting
 * offers neither: its invitations are not the account's to send.
 *
 * A meeting saved with guests opens with its own way, and the user may
 * switch it (Toni, 2026-11-28: "überall umstellbar"). Where the provider
 * then cancels the meeting for its guests — iCloud, as the ORGANIZER line
 * goes (rounds 3 and 4 of `icloud-invite`) — the editors ask first
 * ([`switchConfirmation`]). One occurrence of a series keeps the series'
 * way ([`occurrenceWays`]).
 *
 * Typed structurally, so the desktop and the mobile shapes both fit.
 */
export type InvitationWay = 'provider' | 'file';

/** The calendar capabilities these rules read (`host_core::wire::CalendarRow`). */
export interface WayCalendar {
  supports_scheduling?: boolean;
  invites_by_file?: boolean;
  notifier_name?: string | null;
}

/** The parts of an event these rules read. */
export interface WayEvent {
  attendees?: readonly string[] | null;
  organized_elsewhere?: boolean;
  invites_by_file?: boolean;
  /** The calendar it was read from: its way holds there. */
  calendar_id?: string;
}

/** The ways `calendar` offers for a meeting, in the order the editors list
 *  them. Empty for someone else's meeting. */
export function invitationWays(
  calendar: WayCalendar | null | undefined,
  organizedElsewhere: boolean,
): InvitationWay[] {
  if (organizedElsewhere) return [];
  const ways: InvitationWay[] = [];
  if (calendar?.supports_scheduling === true) ways.push('provider');
  if (calendar?.invites_by_file === true) ways.push('file');
  return ways;
}

/**
 * The ways an edit of ONE occurrence of a series has: the series' own, where
 * the calendar offers it, else the first it offers. The way belongs to the
 * series: Google and Exchange keep it on the series, and an occurrence that
 * went its own way would read back as the series' and mail its guests on the
 * next save (review round 1, finding 3). `original` is the occurrence as
 * opened, which carries its series' way.
 */
export function occurrenceWays(
  ways: readonly InvitationWay[],
  original: WayEvent | null,
): InvitationWay[] {
  const series: InvitationWay = original?.invites_by_file === true ? 'file' : 'provider';
  if (ways.includes(series)) return [series];
  return ways.slice(0, 1);
}

/**
 * The way a meeting saved with guests took, which holds for it: the file
 * where the provider's copy says so (`invites_by_file`), else the
 * provider's. `null` for anything without guests yet.
 */
export function settledInvitationWay(original: WayEvent | null): InvitationWay | null {
  if ((original?.attendees?.length ?? 0) === 0) return null;
  return original?.invites_by_file === true ? 'file' : 'provider';
}

/** The synced preference that remembers the way last chosen in a calendar
 *  (E6). The `calendar.` prefix puts it on the sync whitelist. */
export function invitationWayPrefKey(calendarId: string): string {
  return `calendar.${calendarId}.invitationWay`;
}

/** A stored preference value, or `null` for anything else. */
export function parseInvitationWay(raw: string | null | undefined): InvitationWay | null {
  return raw === 'provider' || raw === 'file' ? raw : null;
}

/**
 * The way an editor opens with. A meeting that has guests keeps its own
 * ([`settledInvitationWay`]), even where its calendar offers only another:
 * a CalDAV meeting with an ORGANIZER on a server that does not schedule
 * stays the provider's (review round 1, finding 16). Anything else — a new
 * event, or one without guests yet — takes the way last chosen in its
 * calendar, and without one the first the calendar offers. `null` when the
 * calendar offers no way at all.
 */
export function initialInvitationWay(input: {
  ways: readonly InvitationWay[];
  original: WayEvent | null;
  last: InvitationWay | null;
}): InvitationWay | null {
  const { ways, original, last } = input;
  const settled = settledInvitationWay(original);
  if (settled != null) return settled;
  if (ways.length === 0) return null;
  return last != null && ways.includes(last) ? last : ways[0];
}

/**
 * The way a save takes now. A meeting's own way holds in the calendar it
 * was read from until the user picks another; in another calendar (a
 * move), and for anything else, the way picked or opened with, where the
 * calendar offers it, else the first it offers.
 */
export function invitationWayNow(input: {
  ways: readonly InvitationWay[];
  original: WayEvent | null;
  calendarId: string;
  picked: InvitationWay | null;
  last: InvitationWay | null;
}): InvitationWay | null {
  const { ways, original, calendarId, picked, last } = input;
  const settled = settledInvitationWay(original);
  const sameCalendar = original?.calendar_id == null || original.calendar_id === calendarId;
  if (settled != null && sameCalendar && picked == null) return settled;
  return effectiveInvitationWay(ways, picked ?? initialInvitationWay({ ways, original, last }));
}

/**
 * The way a save takes: the one chosen where the calendar offers it, else
 * the calendar's only one. A calendar change can leave a choice the new
 * calendar does not offer.
 */
export function effectiveInvitationWay(
  ways: readonly InvitationWay[],
  chosen: InvitationWay | null,
): InvitationWay | null {
  if (chosen != null && ways.includes(chosen)) return chosen;
  return ways.length === 1 ? ways[0] : (ways[0] ?? null);
}

/**
 * Whether a save writes the meeting as one whose invitations the user sends
 * as a file: the file is the way, and someone is invited — or was, in a
 * meeting invited by file whose last guest this edit takes away. That edit
 * stays the file's, so the provider is told nothing (review round 1,
 * finding 1).
 */
export function savesInvitesByFile(
  way: InvitationWay | null,
  attendees: readonly string[],
  original: WayEvent | null,
): boolean {
  return way === 'file' && (attendees.length > 0 || original?.invites_by_file === true);
}

/** Whether an editor asks which way to take: the calendar offers both, and
 *  someone is invited. A saved meeting opens with its own way checked. */
export function asksInvitationWay(
  ways: readonly InvitationWay[],
  attendees: readonly string[],
): boolean {
  return ways.length > 1 && attendees.length > 0;
}

/**
 * The question an editor asks before it switches a saved meeting to `picked`,
 * or `null` where nothing needs asking. Taking a meeting the provider invited
 * for over to the file, on a calendar whose server schedules every change
 * (`always_notifies_attendees`: iCloud and other RFC 6638 servers), cancels
 * it for its guests: iCloud sent a cancellation in every way tried (rounds 3
 * and 4 of `icloud-invite`). A question rather than a sentence, which is
 * easily read past (Toni, 2026-11-28).
 *
 * `calendar` is the one the meeting is STORED in, whatever calendar the form
 * shows now: the cancellation comes from where the original is rewritten or
 * deleted, a move into another calendar or account included, never from the
 * target (review round 3, finding 13). So the answer holds in every calendar
 * the form visits.
 */
export function switchConfirmation(
  calendar: (WayCalendar & { always_notifies_attendees?: boolean }) | null | undefined,
  original: WayEvent | null,
  picked: InvitationWay,
): { key: string; values: Record<string, string> } | null {
  if (picked !== 'file' || settledInvitationWay(original) !== 'provider') return null;
  if (calendar?.always_notifies_attendees !== true) return null;
  const service = calendar.notifier_name?.trim();
  return service
    ? { key: 'dialogs.event.invitationWay.confirmCancelNamed', values: { service } }
    : { key: 'dialogs.event.invitationWay.confirmCancel', values: {} };
}

/**
 * What a create derived from `source` — a copy, a duplicate, an occurrence
 * carved out or moved, a carried copy, a split's tail — keeps of its way of
 * inviting: the file's stays the file's. The host drops it where the target
 * calendar does not offer that way (`guard_invites_by_file`). Spread next to
 * `organizerOf(source)`, so no derived create forgets it (review round 1,
 * finding 15).
 */
export function inviteWayOf(
  source: { invites_by_file?: boolean } | null | undefined,
): { invites_by_file: boolean } {
  return { invites_by_file: source?.invites_by_file === true };
}

/** The i18n key and values of the provider option's label: "Invitation by
 *  iCloud", naming the service where the adapter knows it. */
export function providerWayLabel(calendar: WayCalendar | null | undefined): {
  key: string;
  values: Record<string, string>;
} {
  const service = calendar?.notifier_name?.trim();
  return service
    ? { key: 'dialogs.event.invitationWay.byProviderNamed', values: { service } }
    : { key: 'dialogs.event.invitationWay.byProvider', values: {} };
}
