// What is said of a move whose original is still where it came from, and of an occurrence
// made an event of its own whose place in the series is still taken (`cal_core::moved_words`).

import { coreRule } from './core';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { OriginalLeft } from './generated/OriginalLeft';
import { say } from './say';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The name of a calendar, a list or an address book by its id. */
type NameOf = (id: string) => string | undefined;

interface Moved {
  title: string;
  original_left_in?: OriginalLeft | null;
}

function sentence(
  rule: (row: Moved & { container: string }, names: Record<string, string>) => string,
  { title, original_left_in: left }: Moved,
  nameOf: NameOf,
  container = '',
): string | null {
  if (left == null) return null;
  const names = { [left.container]: nameOf(left.container) ?? left.container };
  return rule({ title, container, original_left_in: left }, names);
}

/** What becomes of the original of `moved`; `null` where it is gone. */
export const originalKeptSentence = (
  moved: Moved,
  nameOf: NameOf,
  t: Translate,
): string | null =>
  sentence((row, names) => say(coreRule('moved_words', [row], names), t), moved, nameOf);

/** What a save says that made one occurrence of a series an event of its own
 *  (`detached`); `null` where its place in the series is gone. */
export const detachedOccurrenceKeptSentence = (
  detached: Moved & { calendar_id: string },
  nameOf: NameOf,
  t: Translate,
): string | null =>
  sentence(
    (row, names) => say(coreRule('detached_words', row, names), t),
    detached,
    nameOf,
    detached.calendar_id,
  );

/** Whether its series is without a detached occurrence: only then is there a gap to tell
 *  its guests of. Not yet while the event or the deletion of its slot waits, as what they
 *  are sent is made from the series as its provider has it. */
export function leavesItsSeries({
  original_left_in: left,
  pending,
}: Pick<CalendarEvent, 'original_left_in' | 'pending'>): boolean {
  return left == null && pending == null;
}
