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
 * The way is chosen while a meeting gets its first guests, and stays: a
 * meeting saved with guests keeps its own. Changing it afterwards is not
 * offered, because not every provider can follow — a CalDAV meeting keeps
 * its ORGANIZER, and iCloud would go on mailing the guests.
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

/**
 * The ways `calendar` offers for a meeting, in the order the editors list
 * them. Empty for someone else's meeting.
 *
 * `providerOnly`: the edit changes one occurrence of a series whose guests
 * are not invited by file. Its first guests then come the provider's way,
 * where the calendar has one: Google and Exchange keep the series' choice
 * on the series, and an occurrence that went its own way would read back as
 * the provider's and mail its guests on the next save (review round 1,
 * finding 3).
 */
export function invitationWays(
  calendar: WayCalendar | null | undefined,
  organizedElsewhere: boolean,
  providerOnly = false,
): InvitationWay[] {
  if (organizedElsewhere) return [];
  const ways: InvitationWay[] = [];
  if (calendar?.supports_scheduling === true) ways.push('provider');
  if (calendar?.invites_by_file === true) ways.push('file');
  return providerOnly && ways.includes('provider') ? ['provider'] : ways;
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

/** Whether a meeting's way is settled: it was saved with guests. */
function settled(original: WayEvent | null): boolean {
  return settledInvitationWay(original) != null;
}

/** Whether an editor asks which way to take: the calendar offers both,
 *  someone is invited, and the way is not settled yet. */
export function asksInvitationWay(
  ways: readonly InvitationWay[],
  attendees: readonly string[],
  original: WayEvent | null,
): boolean {
  return ways.length > 1 && attendees.length > 0 && !settled(original);
}

/** The i18n key of the sentence an editor shows instead where the way is
 *  settled as the file, on a calendar whose provider could invite too —
 *  else `null`, and the provider's own notice speaks. */
export function settledWayNote(
  ways: readonly InvitationWay[],
  way: InvitationWay | null,
  attendees: readonly string[],
  original: WayEvent | null,
): string | null {
  return ways.length > 1 && attendees.length > 0 && settled(original) && way === 'file'
    ? 'dialogs.event.invitationWay.settledByFile'
    : null;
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
