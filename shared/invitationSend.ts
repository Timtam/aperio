/**
 * Sending an invitation as a file (DESIGN-invitation-file.md, E9, E11): when
 * an editor offers it after a save, and where the answers go.
 *
 * Typed structurally, so the desktop and the mobile shapes both fit.
 */

/** What a save or a delete of a meeting invited by file offers to send: the
 *  invitation, an update, or a cancellation (stage 7) — to the guests a save
 *  removed, or to all of a deleted meeting's. */
export type InvitationOffer = 'invite' | 'update' | 'cancel';

/** One send a surface offers: the meeting, what to send, to whom where not
 *  to all its guests (a cancellation to removed guests), and the send to
 *  offer once this one is sent or left (the update after that
 *  cancellation). */
export interface InvitationSendOffer<E> {
  event: E;
  offer: InvitationOffer;
  to?: string[];
  then?: InvitationSendOffer<E> | null;
}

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

/** The address of one attendee entry (`Name <address>` or an address),
 *  lower-cased, as `cal_core::attendee::parse` reads it. */
function addressOf(entry: string): string {
  const trimmed = entry.trim();
  const open = trimmed.lastIndexOf('<');
  if (open >= 0) {
    const close = trimmed.indexOf('>', open + 1);
    const inner = close > open ? trimmed.slice(open + 1, close).trim() : '';
    if (inner) return inner.replace(/^mailto:/i, '').toLowerCase();
  }
  return trimmed.replace(/^mailto:/i, '').toLowerCase();
}

/**
 * The guests a save took off a meeting invited by file: entries of
 * `before` whose address `saved` no longer names. They had the invitation
 * and get a cancellation of their own (stage 7). None where the meeting was
 * not invited by file before, or is not after while it still has guests — a
 * meeting switched to its provider's invitations is the provider's to
 * cancel.
 */
export function removedGuests(saved: OfferEvent, before: OfferEvent | null): string[] {
  if (before == null || before.invites_by_file !== true) return [];
  const now = saved.attendees ?? [];
  // A meeting with no guest left reads as not invited by file any more; its
  // last guests still had the file.
  if (now.length > 0 && saved.invites_by_file !== true) return [];
  const kept = new Set(now.map(addressOf));
  return (before.attendees ?? []).filter(
    (entry) => entry.includes('@') && !kept.has(addressOf(entry)),
  );
}

/**
 * What to offer after a save of a meeting invited by file: a cancellation
 * to the guests it removed, then — or alone — the invitation or update
 * [`invitationOffer`] names. `null` for nothing.
 */
export function sendsAfterSave<E extends OfferEvent>(
  saved: E,
  before: OfferEvent | null,
): InvitationSendOffer<E> | null {
  const offer = invitationOffer(saved, before);
  const next: InvitationSendOffer<E> | null = offer ? { event: saved, offer } : null;
  const removed = removedGuests(saved, before);
  if (removed.length === 0) return next;
  return { event: saved, offer: 'cancel', to: removed, then: next };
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
