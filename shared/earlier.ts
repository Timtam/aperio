// What was written before under the title that is being typed: `cal_core::earlier` looks for
// it and chooses.

import type { Earlier } from './generated/Earlier';
import { hostCall } from './hostCall';
import { say } from './say';
import type { CalendarEvent, Task } from './types';

export type { Earlier };

/** What can be asked for. */
export interface EarlierItems {
  events: CalendarEvent;
  tasks: Task;
}
export type Offers<K extends keyof EarlierItems> = readonly Earlier<EarlierItems[K]>[];

/** None. Always this one, so that nothing is drawn anew for it. */
export const NO_OFFERS: readonly never[] = [];

/** Ask for the earlier items to offer for `title`, once nothing was typed for `pauseMs`,
 *  and `show` them. Answers how to take the question back. */
export function askForEarlier<K extends keyof EarlierItems>(
  kind: K,
  title: string,
  lang: string,
  pauseMs: number,
  show: (offers: Offers<K>) => void,
): () => void {
  if (title.trim() === '') {
    show(NO_OFFERS);
    return () => {};
  }
  let isAsked = true;
  const ask = (): Promise<Offers<keyof EarlierItems>> =>
    kind === 'events' ? hostCall('earlier_events', { title, lang }) : hostCall('earlier_tasks', { title });
  const answered = (offers: Offers<keyof EarlierItems>) => {
    if (isAsked) show(offers as Offers<K>);
  };
  const timer = setTimeout(() => {
    // The title is a title first: a search that failed beside it is not worth a word.
    void ask().then(answered, () => answered(NO_OFFERS));
  }, pauseMs);
  return () => {
    isAsked = false;
    clearTimeout(timer);
  };
}

/** One offer in the list under the title. */
export interface OfferOption {
  /** The offer's key. */
  id: string;
  title: string;
  hint?: string;
}

export function offerOptions(
  offers: Offers<keyof EarlierItems>,
  t: (key: string, vars?: Record<string, unknown>) => string,
): OfferOption[] {
  return offers.map(({ key, item, hint }) => ({
    id: key,
    title: item.title,
    hint: hint ? say(hint, t) : undefined,
  }));
}
