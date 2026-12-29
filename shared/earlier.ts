// What was written before under the title that is being typed: `cal_core::earlier` looks for
// it and chooses.

import { coreRule } from './core';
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

/** Those of `offers` that fit what is typed by now, and `offers` itself where all do. */
function fitting<K extends keyof EarlierItems>(offers: Offers<K>, typed: string): Offers<K> {
  if (offers.length === 0) return offers;
  const titles = offers.map(({ item }) => item.title);
  const fits = coreRule('titles_that_fit', titles, typed);
  if (fits.every(Boolean)) return offers;
  const left = offers.filter((_, at) => fits[at]);
  return left.length > 0 ? left : NO_OFFERS;
}

/** Ask for the earlier items to offer for `title`, once nothing was typed for `pauseMs`,
 *  and `show` them. Until then those from before stay that still fit. Answers how to take
 *  the question back. */
export function askForEarlier<K extends keyof EarlierItems>(
  kind: K,
  title: string,
  pauseMs: number,
  show: (next: (before: Offers<K>) => Offers<K>) => void,
): () => void {
  if (title.trim() === '') {
    show(() => NO_OFFERS);
    return () => {};
  }
  show((before) => fitting(before, title));
  let isAsked = true;
  const ask = (): Promise<Offers<keyof EarlierItems>> =>
    hostCall(kind === 'events' ? 'earlier_events' : 'earlier_tasks', { title });
  const answered = (offers: Offers<keyof EarlierItems>) => {
    if (isAsked) show(() => offers as Offers<K>);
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
