// What the phone keeps of the task lists' selection. The blob lives in
// AsyncStorage, under the key and in the shape of the desktop's; which lists
// stay selected against a new listing is `reconcileSelectionTracked` in
// `@aperio/shared`, the rule of both apps.

/** Persisted-selection storage key — identical to the desktop's. */
export const STORAGE_KEY = 'aperio.selection.v1';

export interface PersistedSelection {
  taskLists?: string[];
  /** Mirror set: every task-list id the reconciler has ever seen for this
   *  user. Lets it tell "user actively unticked this" (in known, not in
   *  selection) apart from "freshly appeared, never seen" (not in known) — the
   *  latter is auto-selected. Absent on blobs minted before this field landed;
   *  the reconciler migrates that in one shot. */
  knownTaskListIds?: string[];
  /** Id → the account the list came from, so a list missing from a listing its
   *  account did not answer is not taken for a deleted one. Ids without an
   *  origin are kept. */
  taskListOrigins?: Record<string, string>;
}

/** Add `id` if absent, remove it if present — returning a NEW set. */
export function toggleSet(prev: Set<string>, id: string): Set<string> {
  const next = new Set(prev);
  if (next.has(id)) {
    next.delete(id);
  } else {
    next.add(id);
  }
  return next;
}
