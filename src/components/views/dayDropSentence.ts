// What a drop on a day says (DESIGN-event-time-zone.md, 3.2: K1, K6).
//
// A timed event dropped on a day keeps its time of day on its own clock, so
// on this device it can start at another time, or in rare weeks on another
// day, than the one it was dropped on. The sentence then names where it
// starts now; otherwise the day it was dropped on, as before. Where another
// sentence is said instead of the move (deleted occurrences that came back,
// 253; an original left behind, 277), where it starts now follows it.

import type { CalendarEvent } from '../../api/types';
import type { DateFormatter } from '../../intl/dateFormat';
import { localDateKey } from '../../intl/dateKey';

type Translate = (key: string, values?: Record<string, unknown>) => string;
type Dropped = Pick<CalendarEvent, 'title' | 'start' | 'all_day'>;

/** Where a timed event's start, now `landed`, shows on this device, where
 *  that is another time of day than before or another day than `dayKey`;
 *  `null` where it is where it was dropped. */
function landedElsewhere(event: Dropped, dayKey: string, landed: string | undefined): Date | null {
  if (event.all_day === true || landed === undefined) return null;
  const before = new Date(event.start);
  const after = new Date(landed);
  if (Number.isNaN(after.getTime())) return null;
  const elsewhere =
    localDateKey(after) !== dayKey ||
    after.getHours() !== before.getHours() ||
    after.getMinutes() !== before.getMinutes();
  return elsewhere ? after : null;
}

/** The sentence for `event` dropped on the device's day `dayKey`, its start
 *  now `landed` (where the move reported it). */
export function dayDropSentence(
  event: Dropped,
  dayKey: string,
  landed: string | undefined,
  fmt: DateFormatter,
  t: Translate,
): string {
  const after = landedElsewhere(event, dayKey, landed);
  if (after !== null) {
    return t('views.eventMovedToDayNowAt', {
      title: event.title,
      date: fmt.format(after, 'PPP'),
      time: fmt.format(after, 'p'),
    });
  }
  return t('views.eventMovedToDay', {
    title: event.title,
    date: fmt.format(new Date(`${dayKey}T00:00:00`), 'PPP'),
  });
}

/** `said`, followed by where `event` starts now on this device where its
 *  time of day or day moved (K1, K6): one announcement, as two in the same
 *  frame leave only the last heard. */
export function withLandedAfter(
  said: string,
  event: Dropped,
  dayKey: string,
  landed: string | undefined,
  fmt: DateFormatter,
  t: Translate,
): string {
  const after = landedElsewhere(event, dayKey, landed);
  if (after === null) return said;
  // Named by its title: the sentence before ends on the original left
  // behind (277) or the occurrence that came back (253).
  return `${said} ${t('views.eventNowAt', {
    title: event.title,
    date: fmt.format(after, 'PPP'),
    time: fmt.format(after, 'p'),
  })}`;
}
