/**
 * Sending an invitation as a file (DESIGN-invitation-file.md, E9, E11): when
 * an editor offers it after a save, and where the answers go.
 *
 * Typed structurally, so the desktop and the mobile shapes both fit.
 */

import { joinNames } from './listWords';
import { RECURRENCE_ID_MARKER } from './recurrence';
import { canonicalZone, seriesClockZone } from './seriesClock';

type Translate = (key: string, values?: Record<string, unknown>) => string;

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
  /** A cancellation of this one occurrence alone, the user took out of the
   *  series (Toni, 2026-11-29); `event` is then the series. */
  occurrence?: OccurrenceCancel<E>;
  /** Changed occurrences a delete or a cut took, read before it
   *  ({@link goneOccurrences}): their own guests, who never had the series'
   *  file, get their cancellation in the same send. */
  gone?: E[];
  /** Those changed occurrences could not be read before the delete or the
   *  cut: the dialog says that their own guests get no cancellation. */
  goneUnread?: boolean;
  then?: InvitationSendOffer<E> | null;
}

/** One occurrence a cancellation is for: its slot (an RFC 3339 instant), and
 *  the occurrence as it stood — a changed occurrence's own row, or the
 *  series at that slot — whose guests it goes to. */
export interface OccurrenceCancel<E> {
  slot: string;
  row: E;
}

/** One recipient of a mail, as the core names it. */
export interface MailRecipient {
  name: string | null;
  address: string;
}

/** One occurrence a mail is limited to: the slot it stands in, and where it
 *  is now — a moved occurrence is named by its new time, an all-day one by
 *  its day (`host_core::invitation_mail::MailOccurrence`). */
export interface MailOccurrence {
  slot: string;
  start: string;
  all_day: boolean;
}

/** Who one mail of a send goes to, and the occurrences it is limited to
 *  (`host_core::invitation_mail::MailPlan`): empty for the whole
 *  appointment, else the file for the guests of a single changed
 *  occurrence, or the cancellation of one. */
export interface MailPlan {
  recipients: MailRecipient[];
  occurrences: MailOccurrence[];
  /** Whether the mail cancels: an update carries the cancellation of the
   *  occurrences it cut off to their own guests. */
  cancel?: boolean;
  /** The changed occurrences its series leaves out: its guests were taken
   *  off them, so their series deletes them (Toni, 2026-11-30: "Eigene
   *  Serienfassung"). */
  left_out?: MailOccurrence[];
}

/** The names a mail's recipients go by: the name an entry carries, else
 *  the address. */
export function recipientNames(recipients: readonly MailRecipient[]): string[] {
  return recipients.map((r) => r.name?.trim() || r.address);
}

/**
 * The mail of a send the question names: the first for the whole appointment
 * whose series leaves nothing out, else the only one for the whole
 * appointment (all its guests are off the same occurrences); `-1` where
 * several series versions each leave something out, so that each is named
 * (review round 2).
 */
/** "ohne den Termin am …", or "ohne die Termine am … und …" for several
 *  (review round 3). */
function withoutPhrase(
  leftOut: readonly MailOccurrence[],
  t: Translate,
  when: (occurrence: MailOccurrence) => string,
): string {
  return t('dialogs.sendInvitation.withoutAppointments', {
    count: leftOut.length,
    when: joinNames(leftOut.map(when), t),
  });
}

function mainMail(
  mails: readonly { occurrences: readonly MailOccurrence[]; left_out?: readonly MailOccurrence[] }[],
): number {
  const wholes = mails
    .map((mail, index) => ({ mail, index }))
    .filter(({ mail }) => mail.occurrences.length === 0);
  const plain = wholes.find(({ mail }) => (mail.left_out ?? []).length === 0);
  if (plain) return plain.index;
  return wholes.length === 1 ? wholes[0].index : -1;
}

/**
 * The sentences the send dialog adds to its question: for the mail the
 * question names, where its series leaves changed occurrences out (every
 * guest of the series is off them), "Die Serie geht ohne den Termin am …
 * hinaus."; and for every other mail — the guests of each single changed
 * occurrence, who get a mail of their own (Toni, 2026-11-29: "Zweite Mail im
 * selben Versand"): "Dazu eine eigene Einladung an Bo, nur für den Termin am
 * 8. Dezember 2026 um 10:00."; guests of the series taken off a changed
 * occurrence, whose series leaves it out (Toni, 2026-11-30: "Eigene
 * Serienfassung"): "Ana bekommt eine eigene Fassung der Serie, ohne den
 * Termin am …". Empty where the question says it all.
 * `when` names an occurrence where it is now (`MailOccurrence`).
 */
export function ownMailsSentence(
  plan: readonly MailPlan[],
  update: boolean,
  t: Translate,
  when: (occurrence: MailOccurrence) => string,
): string {
  const main = mainMail(plan);
  return plan
    .map((mail, index) => {
      const guests = joinNames(recipientNames(mail.recipients), t);
      if (mail.occurrences.length > 0) {
        return t(
          mail.cancel === true
            ? 'dialogs.sendInvitation.ownMailCancel'
            : update
              ? 'dialogs.sendInvitation.ownMailUpdate'
              : 'dialogs.sendInvitation.ownMail',
          { guests, when: joinNames(mail.occurrences.map(when), t) },
        );
      }
      // A series that leaves changed occurrences out: the one the question
      // names says so in a sentence of its own; a version for some guests
      // names them. They are counted in the question already, so no "Dazu".
      const leftOut = mail.left_out ?? [];
      if (leftOut.length === 0) return '';
      const without = withoutPhrase(leftOut, t, when);
      return index === main
        ? t('dialogs.sendInvitation.seriesWithout', { without })
        : t('dialogs.sendInvitation.ownMailLeftOut', {
            count: mail.recipients.length,
            guests,
            without,
          });
    })
    .filter((sentence) => sentence.length > 0)
    .join(' ');
}

/**
 * Who one further mail of a send goes to and, for a mail limited to an
 * occurrence, which one: a guest of two occurrences gets two mails, told
 * apart only by this (review round 2). "An Carl, für den Termin am 28.
 * Dezember 2026 um 10:00".
 */
export function mailAddressee(
  mail: {
    recipients: readonly MailRecipient[];
    occurrences: readonly MailOccurrence[];
    left_out?: readonly MailOccurrence[];
  },
  t: Translate,
  when: (occurrence: MailOccurrence) => string,
): string {
  const guests = joinNames(recipientNames(mail.recipients), t);
  if (mail.occurrences.length > 0) {
    return t('dialogs.sendInvitation.toGuestsFor', {
      guests,
      when: joinNames(mail.occurrences.map(when), t),
    });
  }
  // A series of their own, without the occurrences they were taken off.
  const leftOut = mail.left_out ?? [];
  return leftOut.length > 0
    ? t('dialogs.sendInvitation.toGuestsWithout', {
        guests,
        without: withoutPhrase(leftOut, t, when),
      })
    : t('dialogs.sendInvitation.toGuests', { guests });
}

/**
 * What a send of several mails came to, one sentence each: a single mail, or
 * the one the question names ({@link mainMail}), as `sentence` says it; each
 * other mail named by its guests and its occurrence ("An Carl, für den
 * Termin am …: …"), or by the occurrences its series leaves out ("An Bo,
 * ohne den Termin am …: …").
 */
export function sentMailsSentence<S>(
  mails: readonly {
    recipients: MailRecipient[];
    occurrences: readonly MailOccurrence[];
    /** Whether the mail cancelled: a send can hold both. */
    cancel?: boolean;
    left_out?: readonly MailOccurrence[];
    sent: S;
  }[],
  sentence: (sent: S, cancel: boolean) => string,
  t: Translate,
  when: (occurrence: MailOccurrence) => string,
): string {
  const main = mainMail(mails);
  return mails
    .map((mail, index) =>
      mails.length === 1 || index === main
        ? sentence(mail.sent, mail.cancel === true)
        : t('dialogs.sendInvitation.toMail', {
            addressee: mailAddressee(mail, t, when),
            sentence: sentence(mail.sent, mail.cancel === true),
          }),
    )
    .join(' ');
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
  tzid?: string | null;
  end_tzid?: string | null;
  attendees?: readonly string[] | null;
  invites_by_file?: boolean;
}

/** The clock a zone names, so two spellings of one zone compare equal: none,
 *  every name of UTC and a name tzdata does not know are one clock, an alias
 *  is its zone. */
function clockOf(zone: string | null | undefined): string | null {
  const named = seriesClockZone(zone ?? null);
  return named === null ? null : (canonicalZone(named) ?? named);
}

/** Whether the start or the end of an event with times of day moved to
 *  another clock. An all-day event has no zone (DESIGN-event-time-zone.md,
 *  T2); one that became all-day, or got times, changed anyway. */
function zonesChanged(saved: OfferEvent, before: OfferEvent): boolean {
  if ((saved.all_day ?? false) || (before.all_day ?? false)) return false;
  return (
    clockOf(saved.tzid) !== clockOf(before.tzid) ||
    clockOf(saved.end_tzid) !== clockOf(before.end_tzid)
  );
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
  // Times as instants: one row spells `…T09:00:00Z`, another `….000Z`.
  const sameInstant = (a?: string, b?: string) =>
    a === b || (a != null && b != null && Date.parse(a) === Date.parse(b));
  const changed =
    (saved.title ?? '') !== (before.title ?? '') ||
    !sameInstant(saved.start, before.start) ||
    !sameInstant(saved.end, before.end) ||
    (saved.all_day ?? false) !== (before.all_day ?? false) ||
    (saved.location ?? '') !== (before.location ?? '') ||
    (saved.description ?? '') !== (before.description ?? '') ||
    JSON.stringify(saved.recurrence ?? null) !== JSON.stringify(before.recurrence ?? null) ||
    // The zones sit on the event (DESIGN-event-time-zone.md, T1), and the
    // guests' copy shows its times on them and repeats on the start's.
    zonesChanged(saved, before) ||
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
 * and get a cancellation of their own (stage 7) — also when the same save
 * switches the meeting to its provider's invitations, as that provider never
 * invited them and so never cancels them either (review round 6). None
 * where the meeting was not invited by file before.
 */
export function removedGuests(saved: OfferEvent, before: OfferEvent | null): string[] {
  if (before == null || before.invites_by_file !== true) return [];
  const now = saved.attendees ?? [];
  const kept = new Set(now.map(addressOf));
  return (before.attendees ?? []).filter(
    (entry) => entry.includes('@') && !kept.has(addressOf(entry)),
  );
}

/**
 * The changed occurrences a delete or a cut takes from a series invited by
 * file, as `gone` for the send after it ({@link InvitationSendOffer}): the
 * provider's own rows for single occurrences, read before (`rows`), not
 * cancelled, in the slot `fromIso` or later (the cut; every one for a
 * delete), with a guest who has an address.
 */
export function goneOccurrences<
  E extends { id: string; cancelled?: boolean; attendees?: readonly string[] | null },
>(rows: readonly E[], fromIso?: string | null): E[] {
  const from = fromIso != null ? Date.parse(fromIso) : null;
  return rows.filter((row) => {
    const at = row.id.indexOf(RECURRENCE_ID_MARKER);
    const slot = at < 0 ? null : row.id.slice(at + RECURRENCE_ID_MARKER.length);
    if (slot == null || row.cancelled === true) return false;
    if (from != null && !(Date.parse(slot) >= from)) return false;
    return (row.attendees ?? []).some((entry) => entry.includes('@'));
  });
}

/**
 * The changed occurrences a delete or a cut of `meeting` takes, read before
 * it as a send reads the series (`read`: the host's
 * `series_for_invitation`, from the provider wherever the cache is not known
 * to be whole — a window cache, a cache right after a write; review round 1):
 * `gone` for the send after it, from the slot `fromIso` on. A read that
 * fails gives none and `unread`, for the dialog to say that their own guests
 * get no cancellation; the delete goes on.
 */
export async function readGoneOccurrences<
  E extends { id: string; cancelled?: boolean; attendees?: readonly string[] | null },
>(
  meeting: { recurrence?: { rrule?: string | null } | null },
  fromIso: string | null,
  read: () => Promise<E[]>,
  warn: (err: unknown) => void,
): Promise<{ gone: E[]; unread: boolean }> {
  if (!meeting.recurrence?.rrule) return { gone: [], unread: false };
  try {
    return { gone: goneOccurrences(await read(), fromIso), unread: false };
  } catch (err) {
    warn(err);
    return { gone: [], unread: true };
  }
}

/** The fields an offer carries for {@link readGoneOccurrences}' answer. */
export function goneFields<E>(read: { gone: E[]; unread: boolean }): {
  gone?: E[];
  goneUnread?: boolean;
} {
  return {
    ...(read.gone.length > 0 ? { gone: read.gone } : {}),
    ...(read.unread ? { goneUnread: true } : {}),
  };
}

/**
 * The update to offer after one occurrence of a series invited by file was
 * changed in place, or `null`: offered where something the guests see
 * changed in it, its guests included (stage 7). An occurrence owns no rule,
 * so the rule the expanded row carries is no change. The update goes out
 * also when it lost its last guest. A guest taken off it (`slot` given) gets
 * the cancellation of this occurrence first, then the update, whose series
 * for them leaves it out (`MailPlan.left_out`; Toni, 2026-11-30: "Eigene
 * Serienfassung"), so neither it nor a later update brings it back.
 *
 * The update carries `offered` — by default `before`, the occurrence as the
 * guests know it: the send reads its series again (with the change), and
 * the question names the series' guests the file goes to, not the
 * occurrence's, which may be none (review round 7). A surface whose
 * occurrence row is no occurrence id (the phone's master with the slot's
 * times) offers the series row itself (review round 8).
 *
 * The zones on the rows are no change: a row read before its provider
 * carried an occurrence's zones has none. `written` names the zones the save
 * wrote, where the editor knows them (E14): another clock than the one
 * `before` stood on is a change, the instants may stay, and the guests still
 * get the update. Read as clocks, as `invitationOffer` reads them: another
 * name of the same zone, or a UTC name for none, is no change.
 */
export function occurrenceUpdateOffer<E extends OfferEvent>(
  landed: OfferEvent,
  before: E,
  stillOccurrence: boolean,
  offered: E = before,
  slot: string | null = null,
  written: { tzid: string | null; end_tzid: string | null } | null = null,
): InvitationSendOffer<E> | null {
  const byFile = before.invites_by_file === true || landed.invites_by_file === true;
  if (!byFile || !stillOccurrence) return null;
  const zoneChanged =
    written !== null &&
    zonesChanged({ ...before, tzid: written.tzid, end_tzid: written.end_tzid }, before);
  const update: InvitationSendOffer<E> | null =
    zoneChanged ||
    ((landed.attendees?.length ?? 0) === 0 && (before.attendees?.length ?? 0) > 0)
      ? { event: offered, offer: 'update' }
      : invitationOffer(
            // A row read before its provider carried an occurrence's zones
            // has none, and a provider may answer with another spelling: the
            // zones on either row are no change of it. A zone the save
            // changed is said by what the editor wrote (`written`, E14).
            { ...landed, recurrence: null, tzid: null, end_tzid: null, invites_by_file: true },
            { ...before, recurrence: null, tzid: null, end_tzid: null, invites_by_file: true },
          )
        ? { event: offered, offer: 'update' }
        : null;
  // A guest taken off this occurrence alone keeps it in their calendar from
  // the file they had: the cancellation of this occurrence goes to them
  // first, then the update, which leaves it out of their series (TODO: „Wer
  // nur aus einem geänderten Vorkommen entfernt wird, bekommt keine
  // Absage“).
  const removed = removedGuests(
    { ...landed, invites_by_file: true },
    { ...before, invites_by_file: true },
  );
  if (slot == null || removed.length === 0) return update;
  return {
    event: offered,
    offer: 'cancel',
    to: removed,
    occurrence: { slot, row: { ...before, attendees: removed } as E },
    then: update,
  };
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
