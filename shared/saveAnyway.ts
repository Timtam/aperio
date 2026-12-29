// What a calendar loses of the reminders it is given: asked before its defaults change, and
// before a file's appointments go in. A save asks in the core (`cal_core::save_question`).

import { isAfterStart, isFromEnd } from './reminderKinds';
import type { ReminderKind } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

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
 * The question about reminders that the appointments of an import list would lose in
 * `calendar`, summed over all of them, or `null` (Toni, 2026-11-30: "Erinnerung kommt nicht
 * an"; review round 5).
 */
export function remindersQuestion(
  input: {
    calendar: ReminderCalendar;
    appointments: readonly { reminders?: readonly { kind: ReminderKind }[] | null }[];
  },
  t: Translate,
): SaveQuestion | null {
  const calendar = input.calendar?.name ?? '';
  const kept = reminderKeeps(input.calendar);
  const lost = input.appointments.reduce(
    (sum, { reminders }) => addLost(sum, remindersNotArriving(reminders ?? [], kept)),
    { afterStart: 0, fromEnd: 0, beyondFirst: 0 },
  );
  const reasons = (['afterStart', 'fromEnd', 'beyondFirst'] as const)
    .filter((kind) => lost[kind] > 0)
    .map((kind) => t(`dialogs.event.saveAnyway.${kind}`, { calendar, count: lost[kind] }));
  if (reasons.length === 0) return null;
  const ask = t('dialogs.event.saveAnyway.askImport');
  return {
    title: t('dialogs.event.saveAnyway.titleImport'),
    message: [...reasons, ask].join(' '),
    confirm: t('dialogs.event.saveAnyway.yesImport'),
    reasons,
    ask,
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
 * Two questions an import may need as ONE: the first's title, closing question and button,
 * with the reasons of both. Two dialogs in a row would have the second open while the first
 * restores the focus.
 */
export function oneQuestion(
  first: SaveQuestion | null,
  second: SaveQuestion | null,
): SaveQuestion | null {
  if (first === null || second === null) return first ?? second;
  const reasons = [...first.reasons, ...second.reasons];
  return { ...first, message: [...reasons, first.ask].join(' '), reasons };
}
