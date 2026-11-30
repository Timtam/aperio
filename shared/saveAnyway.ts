import { isAfterStart, isFromEnd } from './reminderKinds';
import type { ReminderKind } from './types';
import { zoneCityName } from './zoneFormText';

type Translate = (key: string, values?: Record<string, unknown>) => string;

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
 * reminder.
 */
export function saveAnywayQuestion(
  input: {
    calendar: string;
    utcClock: string | null;
    lost: { afterStart: number; fromEnd: number; beyondFirst?: number };
    placement: boolean;
  },
  t: Translate,
): Question & { zone: boolean } | null {
  const { calendar, utcClock, lost, placement } = input;
  const sentences: string[] = [];
  if (utcClock !== null) {
    sentences.push(
      t('dialogs.event.saveAnyway.utc', { calendar, clock: zoneCityName(utcClock) }),
    );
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
  const reminders = lost.afterStart + lost.fromEnd + beyondFirst;
  if (reminders > 0 && placement) {
    sentences.push(t('dialogs.event.saveAnyway.keepInAperio', { count: reminders }));
  }
  if (sentences.length === 0) return null;
  const ask = t('dialogs.event.saveAnyway.ask');
  return {
    title: t('dialogs.event.saveAnyway.title'),
    message: [...sentences, ask].join(' '),
    confirm: t('dialogs.event.saveAnyway.yes'),
    reasons: sentences,
    ask,
    zone: utcClock !== null,
  };
}

/** A yes/no question with its reasons kept apart, so two can be asked as
 *  one. */
export interface Question {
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
export function oneQuestion<Q extends Question>(
  first: Question | null,
  second: (Q & { zone?: boolean }) | null,
): (Question & { zone: boolean }) | null {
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
