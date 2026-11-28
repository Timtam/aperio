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
 * (`invites_by_file`, read from the provider). Anything else — a new event,
 * or one without guests yet — takes the way last chosen in its calendar, and
 * without one the provider's, where the calendar offers it. `null` when the
 * calendar offers no way at all.
 */
export function initialInvitationWay(input: {
  ways: readonly InvitationWay[];
  original: WayEvent | null;
  last: InvitationWay | null;
}): InvitationWay | null {
  const { ways, original, last } = input;
  if (ways.length === 0) return null;
  if (ways.length === 1) return ways[0];
  if ((original?.attendees?.length ?? 0) > 0) {
    return original?.invites_by_file === true ? 'file' : 'provider';
  }
  return last != null && ways.includes(last) ? last : ways[0];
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

/** Whether a save writes the meeting as one whose invitations the user
 *  sends as a file: the file is the way, and someone is invited. */
export function savesInvitesByFile(
  ways: readonly InvitationWay[],
  chosen: InvitationWay | null,
  attendees: readonly string[],
): boolean {
  return attendees.length > 0 && effectiveInvitationWay(ways, chosen) === 'file';
}

/** Whether a meeting's way is settled: it was saved with guests. */
function settled(original: WayEvent | null): boolean {
  return (original?.attendees?.length ?? 0) > 0;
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
  chosen: InvitationWay | null,
  attendees: readonly string[],
  original: WayEvent | null,
): string | null {
  return ways.length > 1 &&
    attendees.length > 0 &&
    settled(original) &&
    effectiveInvitationWay(ways, chosen) === 'file'
    ? 'dialogs.event.invitationWay.settledByFile'
    : null;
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
