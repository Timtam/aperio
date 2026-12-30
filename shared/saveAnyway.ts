// What a calendar loses of the reminders it is given: asked before its defaults change. A
// save and an import ask in the core (`cal_core::save_question`, `cal_core::import_into`).

import { isAfterStart, isFromEnd } from './reminderKinds';
import type { ReminderKind } from './types';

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
