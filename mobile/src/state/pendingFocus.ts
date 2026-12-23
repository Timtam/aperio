import { pendingActions, type PendingActions, type PendingChange } from '@aperio/shared';

/** Where the screen reader goes after something was done with an entry. */
export type PendingFocus =
  /** Nowhere: the button that was pressed is still there. */
  | { to: 'stay' }
  /** Onto this entry's name. */
  | { to: 'entry'; id: string }
  /** Onto the first line: the list is empty. */
  | { to: 'start' };

/** Whether the entries that are in both lists of ids stand in another order. */
export function isReordered(before: readonly string[], now: readonly string[]): boolean {
  const left = now.filter((id) => before.includes(id));
  return before.filter((id) => now.includes(id)).some((id, at) => left[at] !== id);
}

/**
 * React Native leaves the screen reader's focus where a removed element was,
 * which is nowhere: after `done` with the entry `id`, it goes to the entry
 * itself where only the button went, or to the one beside it.
 *
 * `before` are the entries' ids as they stood, `after` the entries now. An entry
 * that changes its place is taken out and put in again, so it counts as gone too:
 * `moved` says that some did meanwhile.
 */
export function pendingFocusAfter(
  before: readonly string[],
  after: readonly PendingChange[],
  id: string,
  done: keyof PendingActions,
  moved: boolean,
): PendingFocus {
  const still = after.find((change) => change.id === id);
  if (still) return pendingActions(still)[done] && !moved ? { to: 'stay' } : { to: 'entry', id };
  const at = before.indexOf(id);
  const beside = [...before.slice(at + 1), ...before.slice(0, Math.max(at, 0)).reverse()];
  const next = beside.find((other) => after.some((change) => change.id === other));
  if (next) return { to: 'entry', id: next };
  return after.length > 0 ? { to: 'entry', id: after[0].id } : { to: 'start' };
}
