/**
 * A reminder in words, for a row that is read rather than edited: one that a
 * calendar Aperio cannot write to brought with an appointment. Those rows
 * cannot be changed there, so they are shown to read, each in one sentence
 * (Toni, 2026-11-29: "Nur lesbar zeigen").
 *
 * A stored kind reads the way the editors show it (`reminderKindOption`):
 * zero minutes before is "at the start", fewer than zero "after the start",
 * and an all-day appointment's row is a day and a clock time
 * (`allDayReminderOf`), the reading the planner rings it by.
 */

import {
  allDayReminderOf,
  atStartLabelKey,
  clockText,
  reminderKindOption,
  splitRelativeMinutes,
} from './reminderKinds';
import type { ReminderKind } from './types';

type Translate = (key: string, vars?: Record<string, unknown>) => string;

/** "15 minutes", "2 hours", "1 day": the largest whole unit, as the editors
 *  split an amount (`splitRelativeMinutes`). */
function amountOf(minutes: number, t: Translate): string {
  const { amount, unit } = splitRelativeMinutes(Math.abs(minutes));
  return t(`reminders.phrase.${unit}`, { count: amount });
}

/** `mode`: whose reminder it is, as in the editors. A task's counts from when it
 *  is due. */
export function reminderPhrase(
  kind: ReminderKind,
  {
    mode,
    allDay,
    t,
    language,
  }: { mode: 'event' | 'task'; allDay: boolean; t: Translate; language: string },
): string {
  // An all-day appointment's own row: the day, then the time of day.
  if (allDay && (kind.type === 'relative' || kind.type === 'email')) {
    const { day, clock } = allDayReminderOf(kind.minutes_before);
    const dayPart =
      day === 0
        ? t('reminders.kind.onTheDay')
        : t(day < 0 ? 'reminders.phrase.daysBefore' : 'reminders.phrase.daysAfter', {
            count: Math.abs(day),
          });
    const timePart =
      clock === null
        ? t('reminders.phrase.atDayStart')
        : t('reminders.phrase.atClock', { time: clockText(clock) });
    return t('reminders.phrase.allDay', { day: dayPart, time: timePart });
  }
  switch (reminderKindOption(kind)) {
    case 'relative':
      return t(`reminders.phrase.${mode === 'task' ? 'beforeDue' : 'beforeStart'}`, {
        amount: amountOf((kind as { minutes_before: number }).minutes_before, t),
      });
    case 'at_start':
      return t(atStartLabelKey(mode, allDay));
    case 'after_start':
      return t(`reminders.phrase.${mode === 'task' ? 'afterDue' : 'afterStart'}`, {
        amount: amountOf((kind as { minutes_before: number }).minutes_before, t),
      });
    case 'before_end':
      return t('reminders.phrase.beforeEnd', {
        amount: amountOf((kind as { minutes_before: number }).minutes_before, t),
      });
    case 'at_end':
      return t('reminders.kind.atEnd');
    case 'after_end':
      return t('reminders.phrase.afterEnd', {
        amount: amountOf((kind as { minutes_before: number }).minutes_before, t),
      });
    case 'absolute': {
      const at = new Date((kind as { at: string }).at);
      const when = Number.isNaN(at.getTime())
        ? (kind as { at: string }).at
        : new Intl.DateTimeFormat(language, { dateStyle: 'long', timeStyle: 'short' }).format(
            at,
          );
      return t('reminders.phrase.absolute', { when });
    }
    case 'app_start':
      return t('reminders.kind.appStart');
  }
}
