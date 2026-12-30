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

/** Those of what was `found` a moment ago that are shown under what is `typed` now. */
export function offersFor<K extends keyof EarlierItems>(
  found: Offers<K>,
  typed: string,
): Offers<K> {
  if (found.length === 0) return NO_OFFERS;
  const titles = found.map(({ item }) => item.title);
  const isShown = coreRule('titles_shown', titles, typed);
  const shown = found.filter((_, at) => isShown[at]);
  return shown.length > 0 ? shown : NO_OFFERS;
}

/** Look for the earlier items to offer for `title`, once nothing was typed for `pauseMs`,
 *  and hand over what was `found`; until then `offersFor` goes on with what was found
 *  before. Answers how to take the question back. */
export function askForEarlier<K extends keyof EarlierItems>(
  kind: K,
  title: string,
  pauseMs: number,
  found: (offers: Offers<K>) => void,
): () => void {
  if (title.trim() === '') {
    found(NO_OFFERS);
    return () => {};
  }
  let isAsked = true;
  const ask = (): Promise<Offers<keyof EarlierItems>> =>
    hostCall(kind === 'events' ? 'earlier_events' : 'earlier_tasks', { title });
  const answered = (offers: Offers<keyof EarlierItems>) => {
    if (isAsked) found(offers as Offers<K>);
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

/** What became of an offer that was accepted: a note on what did not come along, such as the
 *  calendar, or `false` where nothing was filled in after all. */
export type Filled = string | null | false;

/** Say that an offer was filled in once it was, and the note on it with that: of two
 *  announcements in a row the second cuts off the first. */
export function tellFilled(
  filled: Filled | void | Promise<Filled>,
  applied: string,
  tell: (words: string) => void,
): void {
  const say = (note: Filled | void) => {
    if (note !== false) tell(note ? `${applied} ${note}` : applied);
  };
  if (filled instanceof Promise) void filled.then(say);
  else say(filled);
}

/**
 * Whether a quick-add's container picker outranks the offer's container
 * (decision 160): the user moved it AND left it on something other than the
 * default it showed.
 *
 * Moving alone is not a choice. A closed select fires a change on every arrow
 * key, so a screen-reader user who only listened through the calendars and
 * came back to the top had "chosen" the top calendar, and an accepted offer
 * then landed there instead of where the offer said.
 */
export function pickedOverOffer(
  moved: boolean,
  value: string,
  shownDefault: string | null | undefined,
): boolean {
  return moved && value !== (shownDefault ?? '');
}
