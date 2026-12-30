// Days in the reader's language, from the platform. Nothing here is a rule: which day
// one names is decided in the core, this only says what it is called.

import type { Weekday } from './generated/Weekday';

/** The core's weekdays, Monday first, as RFC 5545 counts a week. */
export const WEEKDAYS_FROM_MONDAY: Weekday[] = [
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
  'sunday',
];

/**
 * A day (`YYYY-MM-DD`) written out in `language`: "15 March 2027", „15. März
 * 2027". Read in UTC, because a day key names a day and not an instant — the
 * desktop and the phone would otherwise write the same day differently.
 */
export function formatLongDay(dayKey: string, language: string): string {
  const date = new Date(`${dayKey}T00:00:00Z`);
  if (Number.isNaN(date.getTime())) return dayKey;
  try {
    return new Intl.DateTimeFormat(language, {
      dateStyle: 'long',
      timeZone: 'UTC',
    }).format(date);
  } catch {
    return dayKey;
  }
}

/** A day (`YYYY-MM-DD`) of a year nobody has to be told: "June 24", „24. Juni“. */
export function formatDayMonth(dayKey: string, language: string): string {
  return new Intl.DateTimeFormat(language, {
    day: 'numeric',
    month: 'long',
    timeZone: 'UTC',
  }).format(new Date(`${dayKey}T00:00:00Z`));
}

/** A day (`YYYY-MM-DD`) with its name: "Wednesday, June 24", „Mittwoch, 24. Juni“. */
export function formatNamedDay(dayKey: string, language: string, withYear = false): string {
  return new Intl.DateTimeFormat(language, {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    ...(withYear ? { year: 'numeric' } : {}),
    timeZone: 'UTC',
  }).format(new Date(`${dayKey}T00:00:00Z`));
}

/** The time of an instant on this device. */
export function formatClock(instant: string, language: string): string {
  return new Intl.DateTimeFormat(language, { timeStyle: 'short' }).format(new Date(instant));
}

/** A time of day, `HH:MM[:SS]`, on nobody's clock in particular. */
export function formatTimeOfDay(time: string, language: string): string {
  return new Intl.DateTimeFormat(language, { timeStyle: 'short', timeZone: 'UTC' }).format(
    new Date(`1970-01-01T${time}Z`),
  );
}

/** The day and the time of an instant on this device. */
export function formatDayAndTime(instant: string, language: string): string {
  return new Intl.DateTimeFormat(language, { dateStyle: 'long', timeStyle: 'short' }).format(
    new Date(instant),
  );
}
