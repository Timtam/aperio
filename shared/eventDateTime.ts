// When a quick add begins its event: the day the view is on, at a sensible time.

/** Format a local Date as `YYYY-MM-DD` for `<input type="date">`.
 *  Built from local components rather than `toISOString()` (which uses
 *  UTC and can shift the day in timezones east of GMT). */
export function dateInput(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

/** Format a local Date as `HH:MM` for `<input type="time">`. */
export function timeInput(d: Date): string {
  const h = String(d.getHours()).padStart(2, '0');
  const m = String(d.getMinutes()).padStart(2, '0');
  return `${h}:${m}`;
}

/** Parse a `YYYY-MM-DD` or full ISO string into a Date at the start of
 *  the local day. Returns null when the input is undefined / invalid. */
export function parseDefaultDate(input: string | undefined): Date | null {
  if (!input) return null;
  const isoDay = input.length >= 10 ? input.slice(0, 10) : input;
  const [y, m, d] = isoDay.split('-').map(Number);
  if (!y || !m || !d) return null;
  const date = new Date(y, m - 1, d, 0, 0, 0);
  return Number.isNaN(date.getTime()) ? null : date;
}

/** Whether two Dates fall on the same local calendar day. */
function sameLocalDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

/** Round `now` up to the next :00 / :30 slot, always landing strictly in
 *  the future (14:00 → 14:30, 14:23 → 14:30, 14:30 → 15:00). */
export function nextHalfHour(now: Date): Date {
  const d = new Date(now);
  d.setSeconds(0, 0);
  // setMinutes(60) rolls over into the next hour at :00.
  d.setMinutes(d.getMinutes() < 30 ? 30 : 60);
  return d;
}

/**
 * Pick the default start/end for a *new* event, Outlook/Google-style:
 *  - anchored on today  → next :00/:30 slot (so it's just ahead of now);
 *  - anchored on another day → 09:00 (a sensible start of the workday);
 *  - no anchor at all   → next full hour from now (legacy fallback).
 * The slot is one hour long.
 */
export function defaultNewEventTimes(
  defaultDate: string | undefined,
  now: Date,
): { start: Date; end: Date } {
  const anchoredDay = parseDefaultDate(defaultDate);
  let start: Date;
  if (anchoredDay) {
    if (sameLocalDay(anchoredDay, now)) {
      start = nextHalfHour(now);
    } else {
      start = new Date(anchoredDay);
      start.setHours(9, 0, 0, 0);
    }
  } else {
    start = new Date(now);
    start.setMinutes(0, 0, 0);
    start.setHours(start.getHours() + 1);
  }
  const end = new Date(start);
  end.setHours(end.getHours() + 1);
  return { start, end };
}
