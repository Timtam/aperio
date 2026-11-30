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
  kept: { afterStart: boolean; beforeEnd: boolean },
): { afterStart: number; fromEnd: number } {
  let afterStart = 0;
  let fromEnd = 0;
  for (const row of rows) {
    if (isAfterStart(row.kind) && !kept.afterStart) afterStart += 1;
    else if (isFromEnd(row.kind) && !kept.beforeEnd) fromEnd += 1;
  }
  return { afterStart, fromEnd };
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
    lost: { afterStart: number; fromEnd: number };
    placement: boolean;
  },
  t: Translate,
): { title: string; message: string; confirm: string; zone: boolean } | null {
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
  const reminders = lost.afterStart + lost.fromEnd;
  if (reminders > 0 && placement) {
    sentences.push(t('dialogs.event.saveAnyway.keepInAperio', { count: reminders }));
  }
  if (sentences.length === 0) return null;
  sentences.push(t('dialogs.event.saveAnyway.ask'));
  return {
    title: t('dialogs.event.saveAnyway.title'),
    message: sentences.join(' '),
    confirm: t('dialogs.event.saveAnyway.yes'),
    zone: utcClock !== null,
  };
}
