import { useSyncExternalStore } from 'react';

import type { PendingChanges } from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';
import { pendingChanges } from '../api/pendingChanges';

// The pending changes, app-wide: the root starts one watcher, which reads the
// list once and again whenever the core says it changed. The settings, the
// header button and the list itself only subscribe, so no screen reads it on
// its own and all of them say the same.

export interface PendingSnapshot {
  /** `null` until the first read. */
  list: PendingChanges | null;
  /** Why the last read failed; the list before it stays. */
  error: unknown;
}

let snapshot: PendingSnapshot = { list: null, error: null };
let reads = 0;
/** The newest read. */
let latest: Promise<void> = Promise.resolve();
const listeners = new Set<() => void>();

/** Read the list again. Resolves once it is there, or the read failed; where a
 *  later read overtakes this one, once that is over. */
export async function reloadPendingChanges(): Promise<void> {
  latest = read(++reads);
  let waited: Promise<void>;
  do {
    waited = latest;
    await waited;
  } while (waited !== latest);
}

async function read(mine: number): Promise<void> {
  let next: PendingSnapshot;
  try {
    next = { list: await pendingChanges(), error: null };
  } catch (error) {
    next = { list: snapshot.list, error };
  }
  // A later read has the newer answer.
  if (mine !== reads) return;
  snapshot = next;
  listeners.forEach((tell) => tell());
}

function subscribe(tell: () => void): () => void {
  listeners.add(tell);
  return () => {
    listeners.delete(tell);
  };
}

/** Keep the list current; the app's root calls it once. Returns its end. */
export function watchPendingChanges(): () => void {
  const watch = CalFfi.addListener('onPendingChanges', () => void reloadPendingChanges());
  void reloadPendingChanges();
  return () => watch.remove();
}

/** The list as last read, for what is said once something is done. */
export const pendingListNow = (): PendingChanges | null => snapshot.list;

/** The list as last read. */
export const usePendingChanges = (): PendingSnapshot =>
  useSyncExternalStore(subscribe, () => snapshot);

/** What `of` makes of the list: a value compared by itself, so the caller
 *  renders only when that changes. */
export const usePendingValue = <T extends number | string | null>(
  of: (list: PendingChanges | null) => T,
): T => useSyncExternalStore(subscribe, () => of(snapshot.list));
