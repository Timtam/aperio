// File import (DESIGN-file-import.md): the rules both shells share once a
// plugin has read a file — which appointment the editor gets, and how what
// was left out is said.

import {
  codedError,
  errorMessageText,
  eventWriteFailureReason,
  saysBusy,
} from './eventWriteError';
import { errorMessage, withLaterForBusy } from './errors';
import {
  intoCalendarFailureText,
  intoCalendarRefusalOf,
  zonesWrittenInto,
  type CalendarIntoWhich,
} from './intoCalendar';
import { joinNames } from './listWords';
import type { ImportedEvent } from './generated/ImportedEvent';
import type { InvitationImport } from './generated/InvitationImport';
import type { SkippedPart } from './generated/SkippedPart';
import type { ZoneSaveRefusal } from './generated/ZoneSaveRefusal';
import { intoCalendarRefusalText } from './zoneEdgeText';
import { zoneCityName } from './zoneFormText';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The token a too large file's error starts with (`host_core::file_import::TOO_LARGE`). */
const TOO_LARGE = 'import-too-large';

/** The most an import reads, in bytes (`host_core::file_import::
 *  MAX_IMPORT_BYTES`). A surface that hands the host a file's bytes hands at
 *  most one past it: enough for the host to call the file too large, without
 *  reading the rest of a large one. */
export const IMPORT_MAX_BYTES = 25 * 1024 * 1024;

/**
 * Why a file could not be imported, in the reader's words. The host says
 * which kind of failure it was by the error's code; the plugin's own detail
 * (a parser's English) goes to the log, not on screen.
 */
export function importFailureSentence(fileName: string, err: unknown, t: Translate): string {
  const code = codedError(err)?.code;
  const message = errorMessageText(err);
  const reason =
    code === 'unsupported'
      ? t('fileImport.reason.unsupported')
      : code === 'invalid_input' && message.startsWith(TOO_LARGE)
        ? t('fileImport.reason.tooLarge')
        : code === 'invalid_input'
          ? t('fileImport.reason.unreadable')
          : code === 'internal'
            ? t('fileImport.reason.notOpened')
            : errorMessage(err);
  return t('fileImport.failed', { file: fileName, reason });
}

/** Who organizes an appointment read from a file, as far as the calendar it
 *  goes to can tell: nobody named, the account itself, someone else — or not
 *  known yet, while the calendar is asked for the account's address. */
export type ImportOwner = 'none' | 'me' | 'someone-else' | 'checking';

/**
 * Who organizes `event`, given the account's address in the target calendar
 * (`undefined` while it is asked, `null` when the calendar has none to give).
 * Addresses compare as `cal_core::attendee::normalize_address` does: no
 * `mailto:`, no case. The adapter asks again with every address the account
 * has when it creates the appointment, so an alias the surface cannot know
 * still reads as the account's own there.
 */
export function importOwner(event: ImportedEvent, own: string | null | undefined): ImportOwner {
  if (!event.organizer?.trim()) return 'none';
  if (own === undefined) return 'checking';
  const normalized = (address: string) => address.trim().replace(/^mailto:/i, '').trim().toLowerCase();
  return own && normalized(own) === normalized(event.organizer) ? 'me' : 'someone-else';
}

/**
 * How an appointment read from a file goes into one calendar
 * (DESIGN-file-import.md, I6):
 *
 * - `new`: nobody organizes it, or the account does — a new appointment, its
 *   invitees kept, editable as any, notified by the usual rules;
 * - `invitation`: someone else organizes it and the calendar keeps
 *   invitations — created as theirs, as the file has it, nobody told
 *   (`tentative`: the account's answer reads "tentative" afterwards);
 * - `set-aside`: someone else organizes it and the calendar has no quiet way
 *   — the account's own appointment, without the organizer and the invitees;
 * - `checking`: not known yet whose it is.
 */
export type ImportInto =
  | { kind: 'new' }
  | { kind: 'invitation'; tentative: boolean }
  | { kind: 'set-aside' }
  | { kind: 'checking' };

export function importInto(
  owner: ImportOwner,
  calendar: { invitation_import?: InvitationImport } | undefined,
): ImportInto {
  if (owner === 'checking') return { kind: 'checking' };
  if (owner !== 'someone-else') return { kind: 'new' };
  const keeps = calendar?.invitation_import ?? 'not-kept';
  return keeps === 'not-kept'
    ? { kind: 'set-aside' }
    : { kind: 'invitation', tentative: keeps === 'kept-tentative' };
}

/**
 * The create an appointment from a file makes in a calendar it goes into as
 * `into` says: the fields the provider keeps for an invitation, and the
 * people. The surfaces add their calendar, the UID and the content.
 */
export function importPeople(
  event: ImportedEvent,
  into: ImportInto,
): {
  attendees: string[];
  organizer: string | null;
  organized_elsewhere: boolean;
  keeps_invitation: boolean;
} {
  switch (into.kind) {
    case 'invitation':
      return {
        attendees: event.attendees,
        organizer: event.organizer ?? null,
        organized_elsewhere: true,
        keeps_invitation: true,
      };
    case 'set-aside':
      return { attendees: [], organizer: null, organized_elsewhere: false, keeps_invitation: false };
    default:
      // The account's own meeting names its organizer so the host keeps the
      // account out of its invitees (decision 72a); nobody else is told
      // anything the usual rules do not tell them.
      return {
        attendees: event.attendees,
        organizer: event.organizer ?? null,
        organized_elsewhere: false,
        keeps_invitation: false,
      };
  }
}

/**
 * The people an editor's create carries (I6): someone else's meeting the
 * calendar keeps goes in as theirs, as the file has it (`importPeople`);
 * anything else carries the form's invitees — and the account's own meeting
 * from a file its organizer, so the host keeps the account out of its
 * invitees (decision 72a). `imported` is `null` for an appointment not from a
 * file.
 */
export function importEditorPeople(
  imported: ImportedEvent | null,
  into: ImportInto | null,
  attendees: string[],
): {
  attendees: string[];
  organizer: string | null;
  organized_elsewhere: boolean;
  keeps_invitation: boolean;
} {
  if (imported && into?.kind === 'invitation') return importPeople(imported, into);
  return {
    attendees,
    organizer: into?.kind === 'new' ? (imported?.organizer ?? null) : null,
    organized_elsewhere: false,
    keeps_invitation: false,
  };
}

/** What the editor says about an appointment going into `calendar` as
 *  `into` says, or `null` when there is nothing to say. */
export function importIntoSentence(
  event: ImportedEvent,
  into: ImportInto,
  // The calendar named only where it is set aside, which is asked now.
  _calendar: string,
  t: Translate,
): string | null {
  const organizer = event.organizer?.trim() ?? '';
  switch (into.kind) {
    case 'invitation':
      return t(into.tentative ? 'fileImport.invitation.keptTentative' : 'fileImport.invitation.kept', {
        organizer,
      });
    // Set aside: asked on "Anlegen" (`importConfirmation`), not said here.
    default:
      return null;
  }
}

/**
 * The one question before an import writes what the person may not expect
 * (Toni, 2026-11-30: "Einladung ohne Teilnehmer", "Termin schon da",
 * "Doppelte nicht erkennbar"), or `null` where it writes at once: someone
 * else's invitation the calendar cannot keep, which becomes the person's own
 * without its people; an appointment the calendar holds already, imported as
 * a copy; and a calendar that cannot tell what it holds (it keeps no file's
 * UID, or the check failed), where what is there would come twice. A kept
 * invitation keeps its UID wherever it is kept (Google's primary calendar
 * imports it by it), so a second one is refused as `uid-taken` and comes
 * nowhere twice: such rows ask nothing. After a failed check the calendar
 * keeps the UID, and whether it refuses a second one is its own (CalDAV
 * does): what is there "might" come twice. All reasons in one question — the
 * list never chains dialogs. `rows` are the rows written, by their place in
 * `events`; the editor passes its one.
 */
export function importConfirmation(
  input: {
    events: readonly ImportedEvent[];
    rows: readonly number[];
    into: (index: number) => ImportInto;
    held: HeldCheck;
    calendar: string;
    surface: 'editor' | 'list';
  },
  t: Translate,
): {
  title: string;
  message: string;
  confirm: string;
  reasons: string[];
  ask: string;
} | null {
  const { events, rows, into, held, calendar, surface } = input;
  const editor = surface === 'editor';
  const titles = (indices: readonly number[]) =>
    joinNames(
      indices.map((index) => t('fileImport.list.quoted', { title: events[index].title })),
      t,
    );
  const reasons: string[] = [];
  const setAside = rows.filter((index) => into(index).kind === 'set-aside');
  if (setAside.length > 0) {
    reasons.push(
      editor
        ? t('fileImport.invitation.setAside', {
            organizer: events[setAside[0]].organizer?.trim() ?? '',
            calendar,
          })
        : t('fileImport.confirm.setAside', {
            count: setAside.length,
            titles: titles(setAside),
            calendar,
          }),
    );
  }
  if (held.status === 'known') {
    const copies = rows.filter((index) => held.held.has(index));
    if (copies.length > 0) {
      reasons.push(
        editor
          ? t('fileImport.held.editor', { calendar })
          : t('fileImport.confirm.copies', { count: copies.length, titles: titles(copies), calendar }),
      );
    }
  } else if (
    (held.status === 'unknowable' || held.status === 'failed') &&
    rows.some((index) => events[index].uid?.trim() && into(index).kind !== 'invitation')
  ) {
    const failed = held.status === 'failed';
    const key = failed
      ? editor
        ? 'fileImport.held.editorFailed'
        : 'fileImport.held.checkFailed'
      : editor
        ? 'fileImport.held.editorUnknowable'
        : 'fileImport.held.unknowable';
    reasons.push(
      t(key, { calendar }),
      t(failed ? 'fileImport.confirm.mayDouble' : 'fileImport.confirm.doubled'),
    );
  }
  if (reasons.length === 0) return null;
  const ask = t(editor ? 'fileImport.confirm.askEditor' : 'fileImport.confirm.askList');
  return {
    title: editor
      ? t('fileImport.confirm.titleEditor')
      : t('fileImport.confirm.titleList', { count: rows.length }),
    message: [...reasons, ask].join(' '),
    confirm: t(editor ? 'fileImport.confirm.yesEditor' : 'fileImport.confirm.yesList'),
    reasons,
    ask,
  };
}

/** One part a file held that is not imported, in words. */
function skippedPartText(part: SkippedPart, t: Translate): string {
  const title = part.title?.trim();
  return title
    ? t(`fileImport.skipped.${part.kind}.titled`, { title })
    : t(`fileImport.skipped.${part.kind}.untitled`);
}

/**
 * What the file held that is not imported, as one sentence — each part by
 * its kind and title, never a count (reference: name, don't count) — or
 * `null` when everything came along.
 */
export function skippedSentence(skipped: readonly SkippedPart[], t: Translate): string | null {
  if (skipped.length === 0) return null;
  const parts = skipped.map((part) => skippedPartText(part, t));
  return t('fileImport.skipped.sentence', { parts: joinNames(parts, t) });
}

/** A minute, in milliseconds. */
const MINUTE = 60_000;

/**
 * The stretch to ask a calendar about before an import (I4): from the
 * earliest start to the latest end of the file's appointments, a minute wider
 * either side so one that takes no time is found too; `null` for none. A
 * calendar lists a series it holds by an occurrence in the stretch, and the
 * same series starts where the file's does.
 */
export function importSpan(events: readonly ImportedEvent[]): { start: string; end: string } | null {
  let start = Infinity;
  let end = -Infinity;
  for (const event of events) {
    start = Math.min(start, Date.parse(event.start));
    end = Math.max(end, Date.parse(event.end));
  }
  if (!Number.isFinite(start) || !Number.isFinite(end)) return null;
  return {
    start: new Date(start - MINUTE).toISOString(),
    end: new Date(end + MINUTE).toISOString(),
  };
}

/**
 * Which of a file's appointments a calendar already holds, by their place in
 * the file: those whose UID one of the calendar's rows carries (I4). One
 * without a UID — a changed occurrence the file gave as an appointment of its
 * own, a file that names none — never is: nothing says it is the same one.
 */
export function alreadyHeld(
  events: readonly ImportedEvent[],
  rows: readonly { ical_uid?: string | null }[],
): Set<number> {
  const held = new Set(
    rows.map((row) => row.ical_uid?.trim()).filter((uid): uid is string => !!uid),
  );
  const out = new Set<number>();
  events.forEach((event, index) => {
    const uid = event.uid?.trim();
    if (uid && held.has(uid)) out.add(index);
  });
  return out;
}

/** What a calendar already holds of a file's appointments (I4): still being
 *  asked, could not be asked, which ones, by their place in the file — or not
 *  to be told at all: a calendar that keeps no file's UID
 *  (`Calendar.keeps_uid`) is not asked, as no answer could find anything. */
export type HeldCheck =
  | { status: 'checking' }
  | { status: 'failed' }
  | { status: 'unknowable' }
  | { status: 'known'; held: ReadonlySet<number> };

/**
 * The rows an import list keeps chosen once a calendar answered what it holds
 * (I4): those it holds unchecked, and those unchecked for the calendar asked
 * before (`before`) checked again where this one does not hold them. Every
 * other choice the person made stays.
 */
export function rechosenForHeld(
  chosen: ReadonlySet<number>,
  before: ReadonlySet<number>,
  held: ReadonlySet<number>,
): Set<number> {
  const next = new Set(chosen);
  for (const index of before) if (!held.has(index)) next.add(index);
  for (const index of held) next.delete(index);
  return next;
}

/** The appointments at `rows` of a file, named as the ones `calendar` holds
 *  already: each by its title, never a count. Only those `calendar` can take
 *  for their zones are offered as a copy; the ones it cannot (`refused`,
 *  K3) cannot be checked, and are named apart as unchecked only. */
export function heldSentence(
  events: readonly ImportedEvent[],
  rows: ReadonlySet<number>,
  calendar: string,
  t: Translate,
  refused?: ReadonlyMap<number, unknown>,
): string {
  const titles = (pick: (index: number) => boolean) =>
    joinNames(
      events
        .filter((_, index) => rows.has(index) && pick(index))
        .map((event) => t('fileImport.list.quoted', { title: event.title })),
      t,
    );
  const stuck = [...rows].filter((index) => refused?.has(index));
  if (stuck.length === 0) {
    return t('fileImport.held.some', { calendar, titles: titles(() => true) });
  }
  if (stuck.length === rows.size) {
    return t('fileImport.held.someRefused', { calendar, titles: titles(() => true) });
  }
  return [
    t('fileImport.held.some', { calendar, titles: titles((index) => !refused?.has(index)) }),
    t('fileImport.held.alsoRefused', { titles: titles((index) => !!refused?.has(index)) }),
  ].join(' ');
}

/** What an import list says about what `calendar` holds of the file, or
 *  `null` when the file names no UID and there was nothing to ask.
 *  `refused` as for `heldSentence`. */
export function heldStatusSentence(
  events: readonly ImportedEvent[],
  check: HeldCheck,
  calendar: string,
  t: Translate,
  refused?: ReadonlyMap<number, unknown>,
): string | null {
  if (!events.some((event) => event.uid?.trim())) return null;
  switch (check.status) {
    case 'checking':
      return t('fileImport.held.checking', { calendar });
    case 'failed':
      return t('fileImport.held.checkFailed', { calendar });
    case 'unknowable':
      return t('fileImport.held.unknowable', { calendar });
    default:
      return check.held.size === 0
        ? t('fileImport.held.none', { calendar })
        : heldSentence(events, check.held, calendar, t, refused);
  }
}

/**
 * What an import list says about the meetings someone else organizes among a
 * file's appointments, for the calendar chosen (I6): kept, kept with the
 * answer tentative, or set aside — or `null` while whose one is is still
 * asked, or when none is someone else's. The calendar decides alike for all.
 */
export function invitationListSentence(
  intos: readonly ImportInto[],
  calendar: string,
  t: Translate,
): string | null {
  const invitations = intos.filter((into) => into.kind !== 'new');
  if (invitations.length === 0 || invitations.some((into) => into.kind === 'checking')) {
    return null;
  }
  const first = invitations[0];
  // Set aside: asked on import (`importConfirmation`), not said here.
  if (first.kind === 'set-aside') return null;
  return t(
    first.kind === 'invitation' && first.tentative
      ? 'fileImport.invitation.listKeptTentative'
      : 'fileImport.invitation.listKept',
    { calendar },
  );
}

/** When an appointment from a file takes place, as an import list says it:
 *  its day, its times unless it lasts all day, and that it repeats. `format`
 *  writes a day and a time of day the surface's way. */
export function importWhen(
  event: ImportedEvent,
  format: { date: (at: Date) => string; time: (at: Date) => string },
  t: Translate,
): string {
  const start = new Date(event.start);
  const text = event.all_day
    ? t('fileImport.list.allDay', { date: format.date(start) })
    : t('fileImport.list.timed', {
        date: format.date(start),
        time: `${format.time(start)}–${format.time(new Date(event.end))}`,
      });
  return event.recurrence ? `${text}, ${t('fileImport.list.series')}` : text;
}

/** One row of an import list: the title, when, — where `calendar` holds it
 *  already — that it is there, or goes in as a copy while checked, and —
 *  where the calendar cannot take its zones (`refusal`, K3) — why. */
export function importRowLabel(
  event: ImportedEvent,
  when: string,
  held: boolean,
  chosen: boolean,
  calendar: string,
  t: Translate,
  refusal?: ZoneSaveRefusal,
): string {
  return [
    event.title,
    when,
    held ? t(chosen ? 'fileImport.held.rowCopy' : 'fileImport.held.row', { calendar }) : null,
    intoCalendarRefusalText(refusal, 'import', t),
  ]
    .filter(Boolean)
    .join(', ');
}

/**
 * The appointments of a file `calendar` cannot take for their zones (K3), by
 * their place in the file, each with the core's refusal (`zonesIntoCalendar`,
 * the editor's rule for a row going into a calendar): a zone the calendar
 * cannot store, or an end on another clock where it keeps none of its own.
 * None while no calendar is known. An import list shows them unchecked, with
 * the reason, and does not write them; "Edit …" is the way to another zone.
 */
export function zoneRefusedRows(
  events: readonly ImportedEvent[],
  calendar: CalendarIntoWhich,
): Map<number, ZoneSaveRefusal> {
  const out = new Map<number, ZoneSaveRefusal>();
  if (calendar == null) return out;
  // Asked once for each kind of row: the judgment reads only these, and a
  // large file repeats them (review round 2).
  const judged = new Map<string, ZoneSaveRefusal | undefined>();
  events.forEach((event, index) => {
    const key = JSON.stringify([
      event.tzid ?? null,
      event.end_tzid ?? null,
      event.all_day,
      event.recurrence?.rrule ?? null,
    ]);
    if (!judged.has(key)) judged.set(key, intoCalendarRefusalOf(event, calendar));
    const refusal = judged.get(key);
    if (refusal) out.set(index, refusal);
  });
  return out;
}

/** One refused appointment in a sentence: its title and, in brackets, the
 *  zone the calendar cannot store, or that its end is on another clock. */
function zoneRefusedTitle(event: ImportedEvent, refusal: ZoneSaveRefusal, t: Translate): string {
  return refusal.reason === 'not_storable'
    ? t('fileImport.zone.rowNotStorable', { title: event.title, clock: zoneCityName(refusal.zone) })
    : t('fileImport.zone.rowEndZone', { title: event.title });
}

/**
 * What an import list says about the appointments `calendar` cannot take for
 * their zones (K3): each by its title and why, never a count, with the ways
 * out (another calendar, or the editor and another zone there; a kept
 * invitation's zones cannot be changed there, so another calendar comes
 * first) — as the note under the calendar and when a change of calendar
 * brings them (`after` false: they are unchecked), or once the rest is
 * imported (`after`: they were not). Rows the list imported already
 * (`imported`, through the editor) are not named, nor, where `chosen` is
 * given, rows the import was not to write anyway: unchecked by the person,
 * or as held (I4). `null` when none is left.
 */
export function zoneRefusedSentence(
  events: readonly ImportedEvent[],
  refused: ReadonlyMap<number, ZoneSaveRefusal>,
  calendar: string,
  t: Translate,
  {
    imported,
    chosen,
    after = false,
  }: { imported?: ReadonlySet<number>; chosen?: ReadonlySet<number>; after?: boolean } = {},
): string | null {
  const rows = [...refused].filter(
    ([index]) => !imported?.has(index) && (chosen === undefined || chosen.has(index)),
  );
  if (rows.length === 0) return null;
  return t(after ? 'fileImport.zone.notImported' : 'fileImport.zone.some', {
    count: rows.length,
    calendar,
    titles: joinNames(
      rows.map(([index, refusal]) => zoneRefusedTitle(events[index], refusal, t)),
      t,
    ),
  });
}

/**
 * What an import list says when some of the chosen appointments did not
 * arrive whole: how many did, of how many, each one that did not by its title,
 * with its own reason — never a sentence that says nothing was created after
 * some were —, and each one that may stand (`standing`: a create that landed
 * and failed later, or whose answer was lost; decision 277), not offered
 * again. A busy
 * provider's ends with "try again later" (decision 272), as every frame that
 * embeds a busy reason does.
 */
export function partlyImportedSentence(
  failed: readonly { title: string; err: unknown }[],
  done: number,
  count: number,
  calendar: string,
  t: Translate,
  standing: readonly { title: string; err: unknown }[] = [],
): string {
  const titled = (rows: readonly { title: string; err: unknown }[]) =>
    joinNames(
      rows.map((f) =>
        t('fileImport.list.failedTitle', {
          title: f.title,
          // A row the calendar refused for its zones as it was written (K3):
          // the row's own reason.
          reason: intoCalendarFailureText(f.err, 'import', t) ?? eventWriteFailureReason(f.err, t),
        }),
      ),
      t,
    );
  const head =
    failed.length > 0
      ? t('fileImport.list.partly', { done, count, calendar, titles: titled(failed) })
      : t('fileImport.list.whole', { done, count, calendar });
  const sentence = [
    head,
    standing.length > 0
      ? t('fileImport.list.standing', { count: standing.length, titles: titled(standing) })
      : null,
  ]
    .filter(Boolean)
    .join(' ');
  const busy = failed.find((f) => saysBusy(f.err));
  return busy ? withLaterForBusy(sentence, busy.err, t) : sentence;
}

/**
 * What an import list says once it wrote, where it stays open: some rows did
 * not arrive whole (`partlyImportedSentence`), or rows the calendar cannot
 * take for their zones are left (`notImported`, `zoneRefusedSentence` with
 * `after`), named after what did arrive (K3). `null` where every chosen row
 * arrived and none is left: the list closes and says
 * `fileImport.list.done`.
 */
export function importedNotice(
  outcome: {
    failed: readonly { title: string; err: unknown }[];
    standing: readonly { title: string; err: unknown }[];
    done: number;
    count: number;
    calendar: string;
    notImported: string | null;
  },
  t: Translate,
): string | null {
  const { failed, standing, done, count, calendar, notImported } = outcome;
  const whole = failed.length === 0 && standing.length === 0;
  if (whole && !notImported) return null;
  return [
    whole
      ? t('fileImport.list.done', { count: done, calendar })
      : partlyImportedSentence(failed, done, count, calendar, t, standing),
    notImported,
  ]
    .filter(Boolean)
    .join(' ');
}

/** The calendar an import list writes into: its id, and its row as far as
 *  the zone judgment reads it. */
export type ImportCalendar = { id: string } & NonNullable<CalendarIntoWhich>;

/**
 * The create an import list writes for one appointment from a file into
 * `calendar`, as `into` says (I6), nobody told: its alarms, or the
 * calendar's defaults where the file has none, as for an appointment nobody
 * chose reminders for; and the file's UID, so importing it again finds it
 * (I4) — unless the calendar holds it already (`held`): then it is a copy,
 * under a UID of its own. Its zones are the core's for that calendar
 * (`zonesWrittenInto`): the file's, none for one with times where the
 * calendar stores none (K7). Throws `IntoCalendarRefusedError` for one the
 * calendar cannot take (K3), which a list never offers.
 */
export function importedCreate(
  entry: ImportedEvent,
  into: ImportInto,
  calendar: ImportCalendar,
  held: boolean,
) {
  const zones = zonesWrittenInto(entry, calendar);
  return {
    calendar_id: calendar.id,
    title: entry.title,
    description: entry.description ?? null,
    location: entry.location ?? null,
    start: entry.start,
    end: entry.end,
    all_day: entry.all_day,
    recurrence: entry.recurrence ?? null,
    ...zones,
    color_label: null,
    reminders: entry.reminders,
    sound: null,
    ...importPeople(entry, into),
    send_invitations: false,
    use_calendar_defaults: entry.reminders.length === 0,
    uid_to_keep: held ? null : (entry.uid ?? null),
  };
}
