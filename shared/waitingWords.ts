/** What is said of a save that waits (`host_core::waiting_words`): one announcement with
 *  what the action says itself, as a second would cut the first off. */

import type { SavedItem } from './generated/SavedItem';
import { hostCall } from './hostCall';
import { isProviderOverride } from './recurrence';
import { say } from './say';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

const asSaved = (event: CalendarEvent): SavedItem => ({
  id: event.id,
  was: event.was ?? null,
  container_id: event.calendar_id,
  title: event.title,
  pending: event.pending ?? null,
  is_occurrence: isProviderOverride(event),
});

/**
 * `sentence`, what an action says once its saves are through, with what waits of them:
 * nothing more where every one arrived. `saved` are the events as the saves gave them
 * back.
 */
export async function withWaiting(
  sentence: string,
  saved: readonly (CalendarEvent | null | undefined)[],
  t: Translate,
): Promise<string> {
  const events = saved.filter((event): event is CalendarEvent => event != null);
  if (events.every((event) => event.pending == null)) return sentence;
  const taken = { saved: events.map(asSaved), many: saved.length > 1 };
  const waiting = say(await hostCall('waiting_words', taken), t);
  return waiting === '' ? sentence : `${sentence} ${waiting}`;
}
