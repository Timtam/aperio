// What is said of a move whose original is still where it came from
// (`cal_core::moved_words`).

import { coreRule } from './core';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { OriginalLeft } from './generated/OriginalLeft';
import { say } from './say';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The name of a calendar, a list or an address book by its id. */
type NameOf = (id: string) => string | undefined;

/** What becomes of the original of `moved`; `null` where it is gone. */
export function originalKeptSentence(
  { title, original_left_in: left }: { title: string; original_left_in?: OriginalLeft | null },
  nameOf: NameOf,
  t: Translate,
): string | null {
  if (left == null) return null;
  const names = { [left.container]: nameOf(left.container) ?? left.container };
  return say(coreRule('moved_words', [{ title, container: '', original_left_in: left }], names), t);
}

/** Whether its series is without a detached occurrence: only then is there a gap to tell
 *  its guests of. Not yet while the event or the deletion of its slot waits, as what they
 *  are sent is made from the series as its provider has it. */
export function leavesItsSeries({
  original_left_in: left,
  pending,
}: Pick<CalendarEvent, 'original_left_in' | 'pending'>): boolean {
  return left == null && pending == null;
}
