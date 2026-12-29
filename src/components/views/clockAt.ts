import { rowTimes, type WindowRow } from '@aperio/shared';

import type { DateFormatter } from '../../intl/dateFormat';

const MINUTES_PER_DAY = 24 * 60;

/** A minute of the day `dayKey` as a localised "HH:MM". 1440 is the end-of-day
 *  sentinel (no real Date), so it is spelled literally. */
export function clockAt(minute: number, dayKey: string, fmt: DateFormatter): string {
  if (minute >= MINUTES_PER_DAY) return '24:00';
  const hh = String(Math.floor(minute / 60)).padStart(2, '0');
  const mm = String(minute % 60).padStart(2, '0');
  return fmt.format(new Date(`${dayKey}T${hh}:${mm}:00`), 'p');
}

/** From when to when a timed row runs on its day, localised. */
export function timesOn(
  row: WindowRow,
  dayKey: string,
  fmt: DateFormatter,
): { start: string; end: string } {
  return rowTimes(row, dayKey, (at) => fmt.format(at, 'p'));
}
