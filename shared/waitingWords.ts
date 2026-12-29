/** What is said of a save or a deletion that waits (`host_core::waiting_words`): one
 *  announcement with what the action says itself, as a second would cut the first off. */

import type { SavedItem } from './generated/SavedItem';
import { hostCall } from './hostCall';
import { isProviderOverride } from './recurrence';
import { say } from './say';
import type { CalendarEvent, Contact, Task } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What can wait. */
type Item = Task | Contact | CalendarEvent;
type Saved = Item | null | undefined;

const asSaved = (item: Item): SavedItem => ({
  id: item.id,
  was: item.was ?? null,
  container_id: 'list_id' in item ? item.list_id : item.calendar_id,
  title: 'title' in item ? item.title : item.display_name,
  pending: item.pending ?? null,
  is_occurrence: 'all_day' in item && isProviderOverride(item),
});

/**
 * `sentence`, what an action says once its saves are through, with what waits of them:
 * nothing more where every one arrived. `saved` are the items as the saves gave them
 * back. An action on several (`many`) says how many of them wait.
 */
export async function withWaiting(
  sentence: string,
  saved: readonly Saved[],
  t: Translate,
  { many = saved.length > 1 }: { many?: boolean } = {},
): Promise<string> {
  const items = saved.filter((item): item is Item => item != null);
  if (items.every((item) => item.pending == null)) return sentence;
  const waiting = say(await hostCall('waiting_words', { saved: items.map(asSaved), many }), t);
  return waiting === '' ? sentence : `${sentence} ${waiting}`;
}

/**
 * What a deletion says: `sentence` where the item is gone. Where the deletion waits,
 * `shown` is the item as it stays until then (F1); where you saved it again meanwhile, it
 * is not tried once more.
 */
export async function deletedOrWaiting(
  sentence: string,
  shown: Saved,
  t: Translate,
): Promise<string> {
  if (shown == null) return sentence;
  return say(await hostCall('waiting_deletion_words', { shown: asSaved(shown) }), t);
}
