import type { Message } from './generated/Message';
import { isAfterStart, isFromEnd } from './reminderKinds';
import type { NoticeCalendar } from './notifyAttendees';
import { say } from './say';
import type { ReminderKind } from './types';
import type { AnewLoss, PreparedAnew, SavedMove, WriteAnewMode } from './writtenAnew';
import { zoneCityName } from './zoneFormText';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** How the appointment reaches the calendar: saved by an editor, moved or
 *  copied there (dialog, menu, drag), or imported from a file's list. Each
 *  asks in its own words (review round 5; Toni: "gleich mit ins Paket"). */
export type LossAction = 'save' | 'move' | 'copy' | 'duplicate' | 'import';

const FRAME: Record<LossAction, { title: string; ask: string; yes: string }> = {
  save: {
    title: 'dialogs.event.saveAnyway.title',
    ask: 'dialogs.event.saveAnyway.ask',
    yes: 'dialogs.event.saveAnyway.yes',
  },
  move: {
    title: 'dialogs.event.saveAnyway.titleMove',
    ask: 'dialogs.event.saveAnyway.askMove',
    yes: 'dialogs.event.saveAnyway.yesMove',
  },
  copy: {
    title: 'dialogs.event.saveAnyway.titleCopy',
    ask: 'dialogs.event.saveAnyway.askCopy',
    yes: 'dialogs.event.saveAnyway.yesCopy',
  },
  duplicate: {
    title: 'dialogs.event.saveAnyway.titleDuplicate',
    ask: 'dialogs.event.saveAnyway.askDuplicate',
    yes: 'dialogs.event.saveAnyway.yesDuplicate',
  },
  import: {
    title: 'dialogs.event.saveAnyway.titleImport',
    ask: 'dialogs.event.saveAnyway.askImport',
    yes: 'dialogs.event.saveAnyway.yesImport',
  },
};

/** What a calendar keeps of reminders, as its row says
 *  (`reminder_capabilities`), in the shape `remindersNotArriving` reads. */
function reminderKeeps(
  calendar: { reminder_capabilities?: { after_start?: boolean; before_end?: boolean; one_before_start?: boolean } | null } | null | undefined,
): { afterStart: boolean; beforeEnd: boolean; oneBeforeStart: boolean } {
  const caps = calendar?.reminder_capabilities;
  return {
    afterStart: caps?.after_start ?? false,
    beforeEnd: caps?.before_end ?? false,
    oneBeforeStart: caps?.one_before_start ?? false,
  };
}

/** The sum of what several appointments lose (an import list's rows). */
function addLost(
  a: { afterStart: number; fromEnd: number; beyondFirst: number },
  b: { afterStart: number; fromEnd: number; beyondFirst: number },
): { afterStart: number; fromEnd: number; beyondFirst: number } {
  return {
    afterStart: a.afterStart + b.afterStart,
    fromEnd: a.fromEnd + b.fromEnd,
    beyondFirst: a.beyondFirst + b.beyondFirst,
  };
}

/**
 * The reminders a save hands to a calendar that does not keep them: "after
 * the start" where the calendar keeps none (Google, Exchange, Outlook), and
 * "from the end" where it counts only from the start. The adapter leaves them
 * out rather than fail the write, so they would vanish without a word.
 * `rows` are the rows the surface writes to the calendar — on an event, the
 * attached ones (`attach !== false`); `kept` is what the calendar keeps, as
 * the editors read it (`reminder_capabilities`).
 */
export function remindersNotArriving(
  rows: readonly { kind: ReminderKind }[],
  kept: { afterStart: boolean; beforeEnd: boolean; oneBeforeStart?: boolean },
): { afterStart: number; fromEnd: number; beyondFirst: number } {
  let afterStart = 0;
  let fromEnd = 0;
  // Exchange and Outlook keep ONE "minutes before" reminder: the adapter
  // writes the first such row and leaves out the rest (`one_before_start`).
  let beforeStart = 0;
  for (const row of rows) {
    if (isAfterStart(row.kind) && !kept.afterStart) afterStart += 1;
    else if (isFromEnd(row.kind) && !kept.beforeEnd) fromEnd += 1;
    else if (row.kind.type === 'relative' && row.kind.minutes_before >= 0) beforeStart += 1;
  }
  const beyondFirst = kept.oneBeforeStart === true ? Math.max(0, beforeStart - 1) : 0;
  return { afterStart, fromEnd, beyondFirst };
}

type WithReminders = { reminders?: readonly { kind: ReminderKind }[] | null };

/** What `appointments` written to `calendar` lose of their reminders, summed
 *  over all of them. A series counts with the changed occurrences it brings
 *  (`changed`); `ofChanged` is how many of the lost are theirs. */
export function remindersLostIn(
  calendar: Parameters<typeof reminderKeeps>[0],
  appointments: readonly WithReminders[],
  changed: readonly WithReminders[] = [],
): { afterStart: number; fromEnd: number; beyondFirst: number; ofChanged: number } {
  const kept = reminderKeeps(calendar);
  const lostOf = (rows: readonly WithReminders[]) =>
    rows.reduce(
      (sum, row) => addLost(sum, remindersNotArriving(row.reminders ?? [], kept)),
      { afterStart: 0, fromEnd: 0, beyondFirst: 0 },
    );
  const theirs = lostOf(changed);
  return { ...addLost(lostOf(appointments), theirs), ofChanged: countOf(theirs) };
}

function countOf(lost: { afterStart: number; fromEnd: number; beyondFirst?: number }): number {
  return lost.afterStart + lost.fromEnd + (lost.beyondFirst ?? 0);
}

/**
 * The question before a change of a calendar's default reminders that makes
 * an attached default one the calendar does not keep, or `null` (Toni,
 * 2026-11-30: "Erinnerung kommt nicht an", "Zweite Exchange-Erinnerung"). The
 * defaults save as they change, so it is asked at the change, and only for
 * what the change newly loses: `prev` and `next` are the whole lists, of
 * which only the attached rows (`attach === true`) go into new events.
 */
export function defaultsQuestion(
  input: {
    calendar: string;
    prev: readonly { kind: ReminderKind; attach?: boolean }[];
    next: readonly { kind: ReminderKind; attach?: boolean }[];
    kept: { afterStart: boolean; beforeEnd: boolean; oneBeforeStart?: boolean };
  },
  t: Translate,
): { title: string; message: string; confirm: string } | null {
  const attached = (rows: readonly { kind: ReminderKind; attach?: boolean }[]) =>
    rows.filter((row) => row.attach === true);
  const before = remindersNotArriving(attached(input.prev), input.kept);
  const after = remindersNotArriving(attached(input.next), input.kept);
  const { calendar } = input;
  const sentences: string[] = [];
  if (after.afterStart > before.afterStart) {
    sentences.push(t('dialogs.settings.calendars.defaultsAsk.afterStart', { calendar, count: after.afterStart }));
  }
  if (after.fromEnd > before.fromEnd) {
    sentences.push(t('dialogs.settings.calendars.defaultsAsk.fromEnd', { calendar, count: after.fromEnd }));
  }
  if (after.beyondFirst > before.beyondFirst) {
    sentences.push(t('dialogs.settings.calendars.defaultsAsk.beyondFirst', { calendar }));
  }
  if (sentences.length === 0) return null;
  sentences.push(t('dialogs.settings.calendars.defaultsAsk.ask'));
  return {
    title: t('dialogs.settings.calendars.defaultsAsk.title'),
    message: sentences.join(' '),
    confirm: t('dialogs.settings.calendars.defaultsAsk.yes'),
  };
}

/**
 * The one question before a save that would lose something the calendar
 * cannot store, or `null` where nothing is lost (Toni, 2026-11-30:
 * "Erinnerung kommt nicht an", "Serie auf UTC"): a new series that goes on
 * UTC because the calendar cannot store this device's zone (22a; `utcClock`
 * is that zone, `view.calendarRefuses`), and reminders that would not arrive
 * there. Both in one question, so a save never chains two dialogs. `placement`
 * says whether the editor offers "Nur in Aperio", which keeps such a
 * reminder; not one of a changed occurrence a move brings (`ofChanged`),
 * which has no row there. `action` words the question for a move, a copy or an import
 * list, which write the appointment's reminders as they are (review round
 * 5). `zone` is true where the zone is a reason and can be chosen now, so
 * "Nein" lands on its button; where that picker waits (`zoneWaits`), the
 * question says what helps instead and "Nein" leaves the focus where it was
 * (R3).
 */
export function saveAnywayQuestion(
  input: {
    calendar: string;
    utcClock: string | null;
    lost: { afterStart: number; fromEnd: number; beyondFirst?: number; ofChanged?: number };
    placement: boolean;
    action?: LossAction;
    /** The start's zone picker waits until the save (138a: a stored series
     *  that opened all-day), so no other zone can be chosen before it. */
    zoneWaits?: boolean;
  },
  t: Translate,
): SaveQuestion & { zone: boolean } | null {
  const { calendar, utcClock, lost, placement } = input;
  const zoneWaits = input.zoneWaits === true;
  const frame = FRAME[input.action ?? 'save'];
  const sentences: string[] = [];
  if (utcClock !== null) {
    sentences.push(
      t('dialogs.event.saveAnyway.utc', { calendar, clock: zoneCityName(utcClock) }),
    );
    // What helps where no zone can be chosen now: saving on UTC and choosing
    // one then, or another calendar with all-day on in between: a calendar
    // changed while the times stand keeps the default the start took when
    // all-day went off (46a) ("Nach Stufe 3: kleine Reste", R3).
    if (zoneWaits) {
      sentences.push(
        t('dialogs.event.saveAnyway.utcZoneWaits', {
          edge: t('dialogs.event.zone.startTitle'),
          allDay: t('dialogs.event.fields.allDay'),
        }),
      );
    }
  }
  if (lost.afterStart > 0) {
    sentences.push(t('dialogs.event.saveAnyway.afterStart', { calendar, count: lost.afterStart }));
  }
  if (lost.fromEnd > 0) {
    sentences.push(t('dialogs.event.saveAnyway.fromEnd', { calendar, count: lost.fromEnd }));
  }
  const beyondFirst = lost.beyondFirst ?? 0;
  if (beyondFirst > 0) {
    sentences.push(t('dialogs.event.saveAnyway.beyondFirst', { calendar, count: beyondFirst }));
  }
  const ofChanged = lost.ofChanged ?? 0;
  const inForm = countOf(lost) - ofChanged;
  if (inForm > 0 && placement) {
    sentences.push(
      ofChanged > 0
        ? t('dialogs.event.saveAnyway.keepSeriesInAperio')
        : t('dialogs.event.saveAnyway.keepInAperio', { count: inForm }),
    );
  }
  if (sentences.length === 0) return null;
  const ask = t(frame.ask);
  return {
    title: t(frame.title),
    message: [...sentences, ask].join(' '),
    confirm: t(frame.yes),
    reasons: sentences,
    ask,
    zone: utcClock !== null && !zoneWaits,
  };
}

type ReminderCalendar =
  | {
      name: string;
      reminder_capabilities?: {
        after_start?: boolean;
        before_end?: boolean;
        one_before_start?: boolean;
      } | null;
    }
  | undefined;

/**
 * The question about reminders that appointments written to `calendar` as
 * they are would lose there, summed over all of them, or `null` (review
 * round 5): a move, a copy, an import list. No "Nur in Aperio" sentence:
 * these ways have no row to set it on.
 */
export function remindersQuestion(
  input: {
    calendar: ReminderCalendar;
    appointments: readonly { reminders?: readonly { kind: ReminderKind }[] | null }[];
    action: Exclude<LossAction, 'save'>;
  },
  t: Translate,
): (SaveQuestion & { zone: boolean }) | null {
  const lost = remindersLostIn(input.calendar, input.appointments);
  return saveAnywayQuestion(
    {
      calendar: input.calendar?.name ?? '',
      utcClock: null,
      lost,
      placement: false,
      action: input.action,
    },
    t,
  );
}

/**
 * Why writing an appointment anew loses something (`anewLoss`), one sentence
 * each: it was cancelled, occurrences of it were changed on their own, its
 * guests are told it is cancelled. For a copy and a duplicate the sentences
 * speak of the copy, which may lie in the same calendar; for a move, and an
 * editor's save into another calendar, of that calendar; for a series an
 * editor's save cuts, of its new part.
 */
function anewReasons(
  loss: AnewLoss,
  into: {
    calendar: string;
    source: NoticeCalendar | null | undefined;
    mode: WriteAnewMode | 'split';
  },
  t: Translate,
): string[] {
  const { calendar, source, mode } = into;
  const way = mode === 'move' ? 'Move' : mode === 'split' ? 'Split' : 'Copy';
  const sentences: string[] = [];
  if (loss.cancelled) {
    const what = loss.series ? 'cancelledSeries' : 'cancelled';
    sentences.push(t(`dialogs.event.saveAnyway.${what}${way}`, { calendar }));
  }
  if (loss.changed > 0) {
    sentences.push(t(`dialogs.event.saveAnyway.changed${way}`, { calendar, count: loss.changed }));
  }
  if (loss.outside > 0) {
    sentences.push(t(`dialogs.event.saveAnyway.outside${way}`, { calendar, count: loss.outside }));
  }
  if (loss.guests) {
    const service = source?.notifier_name?.trim();
    sentences.push(
      service
        ? t('dialogs.event.saveAnyway.guestsNamed', { calendar, service })
        : t('dialogs.event.saveAnyway.guests', { calendar }),
    );
  }
  return sentences;
}

/**
 * The question an editor asks before a save that puts the appointment into
 * another calendar, or cuts its series, and loses something there, or `null`:
 * its reasons go with the save's others into one question (`oneQuestion`).
 */
export function savedMoveQuestion(
  { loss, split }: Pick<SavedMove<unknown>, 'loss' | 'split'>,
  into: { calendar: string; source: NoticeCalendar | null | undefined },
  t: Translate,
): SaveQuestion | null {
  const reasons = anewReasons(loss, { ...into, mode: split ? 'split' : 'move' }, t);
  if (reasons.length === 0) return null;
  const ask = t(FRAME.save.ask);
  return {
    title: t(FRAME.save.title),
    message: [...reasons, ask].join(' '),
    confirm: t(FRAME.save.yes),
    reasons,
    ask,
  };
}

/**
 * The one question before an appointment is moved, copied or duplicated
 * (dialog, menu, sidebar drag, Ctrl+D), or `null`: what the new one loses of
 * the old (`anewLoss`), reminders the target does not keep (review round 5),
 * and for a move of someone else's meeting the invitation question
 * (`invitationMoveQuestion`, Toni: "Einladung verschieben"). All in one dialog:
 * the reasons first, then the invitation's own text, which ends with its
 * question, under its title and button. `destructive` where the yes takes
 * something away for good: the original goes with changed occurrences, or
 * somebody is told the meeting is off.
 */
export function eventMoveQuestion(
  input: {
    /** The target calendar, by its row. */
    target: ReminderCalendar;
    /** The calendar it comes from, by its row. */
    source: NoticeCalendar | null | undefined;
    /** What is written: the appointment, and the changed occurrences its
     *  series brings, each with its reminders. A duplicate stays in its
     *  calendar, which keeps them as it did. */
    prepared: Pick<
      PreparedAnew<{ reminders?: readonly { kind: ReminderKind }[] | null }>,
      'row' | 'changed' | 'loss'
    >;
    mode: WriteAnewMode;
    /** The invitation question for a move of someone else's meeting. */
    invitation: Message | null;
  },
  t: Translate,
): { title: string; message: string; confirm: string; destructive: boolean } | null {
  const { target, source, mode, invitation } = input;
  const { row, changed, loss } = input.prepared;
  const reminders =
    mode === 'duplicate'
      ? null
      : remindersQuestion(
          { calendar: target, appointments: [row, ...changed], action: mode },
          t,
        );
  const reasons = [
    ...anewReasons(loss, { calendar: target?.name ?? '', source, mode }, t),
    ...(reminders?.reasons ?? []),
  ];
  if (invitation !== null) {
    return {
      title: t('dialogs.moveCopy.invitationMoveTitle'),
      message: [...reasons, say(invitation, t)].join(' '),
      confirm: t('dialogs.moveCopy.invitationMoveYes'),
      destructive: true,
    };
  }
  if (reasons.length === 0) return null;
  const frame = FRAME[mode];
  return {
    title: t(frame.title),
    message: [...reasons, t(frame.ask)].join(' '),
    confirm: t(frame.yes),
    destructive: loss.guests || (mode === 'move' && loss.changed + loss.outside > 0),
  };
}

/** A yes/no question with its reasons kept apart, so two can be asked as
 *  one. */
export interface SaveQuestion {
  title: string;
  message: string;
  confirm: string;
  /** The sentences that say why, without the closing question. */
  reasons: string[];
  /** The closing question. */
  ask: string;
}

/**
 * Two questions a save may need as ONE: the first's title, closing question
 * and button, with the reasons of both — a save never chains two dialogs
 * (the second would open while the first restores the focus). `zone` stays
 * the second's (`saveAnywayQuestion`).
 */
export function oneQuestion<Q extends SaveQuestion>(
  first: SaveQuestion | null,
  second: (Q & { zone?: boolean }) | null,
): (SaveQuestion & { zone: boolean }) | null {
  if (first === null && second === null) return null;
  if (first === null) return { ...second!, zone: second!.zone === true };
  if (second === null) return { ...first, zone: false };
  const reasons = [...first.reasons, ...second.reasons];
  return {
    title: first.title,
    message: [...reasons, first.ask].join(' '),
    confirm: first.confirm,
    reasons,
    ask: first.ask,
    zone: second.zone === true,
  };
}
