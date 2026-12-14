// What a drop on a day says (DESIGN-event-time-zone.md, 3.2: K1).
//
// A timed event dropped on a day keeps its time of day on its own clock, so
// on this device it can start at another time, or in rare weeks on another
// day, than the one it was dropped on. The sentence then names where it
// starts now; otherwise the day it was dropped on, as before.

import type { CalendarEvent } from '../../api/types';
import type { DateFormatter } from '../../intl/dateFormat';
import { localDateKey } from '../../intl/dateKey';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The sentence for `event` dropped on the device's day `dayKey`, its start
 *  now `landed` (where the move reported it). */
export function dayDropSentence(
  event: Pick<CalendarEvent, 'title' | 'start' | 'all_day'>,
  dayKey: string,
  landed: string | undefined,
  fmt: DateFormatter,
  t: Translate,
): string {
  if (event.all_day !== true && landed !== undefined) {
    const before = new Date(event.start);
    const after = new Date(landed);
    const elsewhere =
      localDateKey(after) !== dayKey ||
      after.getHours() !== before.getHours() ||
      after.getMinutes() !== before.getMinutes();
    if (elsewhere && !Number.isNaN(after.getTime())) {
      return t('views.eventMovedToDayNowAt', {
        title: event.title,
        date: fmt.format(after, 'PPP'),
        time: fmt.format(after, 'p'),
      });
    }
  }
  return t('views.eventMovedToDay', {
    title: event.title,
    date: fmt.format(new Date(`${dayKey}T00:00:00`), 'PPP'),
  });
}
