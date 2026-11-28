/**
 * Sending an invitation as a file (DESIGN-invitation-file.md, E9, E11): when
 * an editor offers it after a save, and where the answers go.
 *
 * Typed structurally, so the desktop and the mobile shapes both fit.
 */

/** What a save of a meeting invited by file offers to send. */
export type InvitationOffer = 'invite' | 'update';

/** The parts of an event these rules read. */
export interface OfferEvent {
  title?: string;
  start?: string;
  end?: string;
  all_day?: boolean;
  location?: string | null;
  description?: string | null;
  recurrence?: unknown;
  attendees?: readonly string[] | null;
  invites_by_file?: boolean;
}

const sameList = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((entry, i) => entry === b[i]);

/**
 * What to offer after `saved` was saved from `before` (`null` for a new
 * meeting): the invitation, where its guests have not had one through this
 * way yet — a new meeting, a meeting's first guests, or one just switched to
 * the file; an update, where something the guests see changed; else nothing.
 */
export function invitationOffer(
  saved: OfferEvent,
  before: OfferEvent | null,
): InvitationOffer | null {
  const guests = saved.attendees ?? [];
  if (saved.invites_by_file !== true || guests.length === 0) return null;
  const hadGuests = (before?.attendees?.length ?? 0) > 0;
  if (before == null || !hadGuests || before.invites_by_file !== true) return 'invite';
  const changed =
    (saved.title ?? '') !== (before.title ?? '') ||
    saved.start !== before.start ||
    saved.end !== before.end ||
    (saved.all_day ?? false) !== (before.all_day ?? false) ||
    (saved.location ?? '') !== (before.location ?? '') ||
    (saved.description ?? '') !== (before.description ?? '') ||
    JSON.stringify(saved.recurrence ?? null) !== JSON.stringify(before.recurrence ?? null) ||
    !sameList(guests, before.attendees ?? []);
  return changed ? 'update' : null;
}

/** Whether an event can be sent as a file now: invited by file, with guests,
 *  the account's own, on a calendar that offers that way and can be
 *  written (a feed's attendees without an ORGANIZER are somebody else's
 *  data: review round 1, finding 6). */
export function sendsByFile(
  event: (OfferEvent & { organized_elsewhere?: boolean }) | null | undefined,
  calendar: { invites_by_file?: boolean; read_only?: boolean } | null | undefined,
): boolean {
  return (
    event?.invites_by_file === true &&
    (event.attendees?.length ?? 0) > 0 &&
    event.organized_elsewhere !== true &&
    calendar?.invites_by_file === true &&
    calendar.read_only !== true
  );
}

/** The synced per-calendar reply address (E9). The `calendar.` prefix puts it
 *  on the sync whitelist. */
export function replyToPrefKey(calendarId: string): string {
  return `calendar.${calendarId}.replyTo`;
}

/** The synced list of reply addresses used before (E9), newest first. */
export const REPLY_ADDRESSES_PREF = 'invitations.replyAddresses';

/** How many used addresses the list keeps. */
export const REPLY_ADDRESSES_KEPT = 10;

/** Whether `text` reads as one mail address. */
export function isMailAddress(text: string): boolean {
  return /^[^\s@<>]+@[^\s@<>]+$/.test(text.trim());
}

/** The stored list, or empty for anything else. */
export function parseAddressList(raw: string | null | undefined): string[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((a): a is string => typeof a === 'string' && isMailAddress(a))
      : [];
  } catch {
    return [];
  }
}

const key = (address: string) => address.trim().toLowerCase();

/** `list` with `address` in front, once, at most [`REPLY_ADDRESSES_KEPT`]
 *  long. */
export function withUsedAddress(list: readonly string[], address: string): string[] {
  const trimmed = address.trim();
  if (!isMailAddress(trimmed)) return [...list];
  return [trimmed, ...list.filter((a) => key(a) !== key(trimmed))].slice(
    0,
    REPLY_ADDRESSES_KEPT,
  );
}

/** The addresses to choose from: the accounts' own first, then those used
 *  before, each once. */
export function knownReplyAddresses(
  accountAddresses: readonly (string | null | undefined)[],
  used: readonly string[],
): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const address of [...accountAddresses, ...used]) {
    if (!address || !isMailAddress(address) || seen.has(key(address))) continue;
    seen.add(key(address));
    out.push(address.trim());
  }
  return out;
}

/** The known addresses offered for what is typed: those containing it, but
 *  not the one already there. */
export function replyAddressOffers(known: readonly string[], typed: string): string[] {
  const text = key(typed);
  return known.filter((a) => key(a) !== text && key(a).includes(text));
}
