import { useCallback, useSyncExternalStore } from 'react';
import type { Kept, Look } from '@aperio/shared';

// What the host keeps, as this app shows it (`shared/kept.ts`).

const NOTHING: Look<never> = { value: undefined, loading: false };

/** What is kept under `key`, to draw by; of no key nothing. */
export function useKept<T>(store: Kept<T>, key: string | null): Look<T> {
  const watch = useCallback(
    (listener: () => void) => (key === null ? () => {} : store.watch([key], listener)),
    [store, key],
  );
  return useSyncExternalStore(watch, () => (key === null ? NOTHING : store.look(key)));
}

/** The same of several keys: ask what is answered while you draw. It is another function
 *  whenever something shown is another. */
export function useAllKept<T>(
  store: Kept<T>,
  keys: readonly string[],
): (key: string) => Look<T> {
  const all = JSON.stringify(keys);
  const watch = useCallback(
    (listener: () => void) => store.watch(JSON.parse(all) as string[], listener),
    [store, all],
  );
  return useSyncExternalStore(watch, store.now);
}
