// What the core answers to a split series ("this and all following"), for tests of the
// surfaces that ask for one.

import type { SeriesSplit, SeriesSplitOutcome } from '@aperio/shared';

type Done = Extract<SeriesSplitOutcome, { cut: 'done' }>;

/** The split a `split_series` call asked for. */
export const splitAsked = (payload: unknown) => (payload as { split: SeriesSplit }).split;

/** Both parts written as they were asked for, the new series under `id`. */
export function splitDone(payload: unknown, id: string): Done {
  const { opened, head_rule, tail } = splitAsked(payload);
  const recurrence = { ...opened.recurrence!, rrule: head_rule };
  const created = { ...opened, ...tail, id };
  return {
    cut: 'done',
    head: { ...opened, recurrence },
    tail: created as unknown as Done['tail'],
  };
}
