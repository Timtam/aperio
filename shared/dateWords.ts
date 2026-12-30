// How a date of this device is written, in both apps the same. Which day is meant is decided
// in the core; this only says what it is called.

const STYLES = {
  /** "Wednesday, December 30, 2026", „Mittwoch, 30. Dezember 2026“ */
  fullDay: { dateStyle: 'full' },
  /** "December 30, 2026", „30. Dezember 2026“ */
  longDay: { dateStyle: 'long' },
  /** "12/30/2026", „30.12.2026“ */
  shortDay: { day: '2-digit', month: '2-digit', year: 'numeric' },
  /** "2:05 PM", „14:05“ */
  clock: { timeStyle: 'short' },
  /** "December 30, 2026 at 2:05 PM", „30. Dezember 2026 um 14:05“ */
  dayAndTime: { dateStyle: 'long', timeStyle: 'short' },
  /** "December 2026", „Dezember 2026“ */
  month: { month: 'long', year: 'numeric' },
  /** "December", „Dezember“ */
  monthName: { month: 'long' },
  /** "Wednesday", „Mittwoch“ */
  weekday: { weekday: 'long' },
  /** "Wed", „Mi“ */
  weekdayShort: { weekday: 'short' },
  /** "W", „M“ */
  weekdayLetter: { weekday: 'narrow' },
} satisfies Record<string, Intl.DateTimeFormatOptions>;

/** One way of writing a date each. */
export type DateWords = Record<keyof typeof STYLES, (date: Date) => string>;

const known = new Map<string, DateWords>();

/** The words for a date in `language`, the same object at every call. */
export function dateWords(language: string): DateWords {
  let words = known.get(language);
  if (!words) {
    words = Object.fromEntries(
      Object.entries(STYLES).map(([name, style]) => [name, writer(language, style)]),
    ) as DateWords;
    known.set(language, words);
  }
  return words;
}

/** Making a formatter is slow, and one made for the device's zone goes on in it after the
 *  device has moved to another. So each is made once, in UTC, and is given what the device's
 *  clock shows as if it were UTC. */
function writer(language: string, style: Intl.DateTimeFormatOptions): (date: Date) => string {
  let format: Intl.DateTimeFormat | undefined;
  return (date) => {
    format ??= new Intl.DateTimeFormat(language, { ...style, timeZone: 'UTC' });
    return format.format(date.getTime() - date.getTimezoneOffset() * 60_000);
  };
}
