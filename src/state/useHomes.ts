import { useMemo, useSyncExternalStore } from 'react';
import {
  homesOf,
  lastUsedNow,
  offersHidden,
  onLastUsed,
  type Homes,
  type SourceKind,
} from '@aperio/shared';

import { useSettings } from './useSettings';

/** The listed calendars, task lists or address books, as places for an item (`shared/homes.ts`); `shown`
 *  are those this device shows. */
export function useHomes<H extends { id: string; read_only: boolean }>(
  kind: SourceKind,
  listed: readonly H[],
  shown: ReadonlySet<string>,
): Homes<H> {
  const hiddenToo = offersHidden(useSettings(), kind);
  const lastUsed = useSyncExternalStore(onLastUsed, lastUsedNow)[kind];
  return useMemo(
    () => homesOf(listed, { shown, hiddenToo, lastUsed }),
    [listed, shown, hiddenToo, lastUsed],
  );
}
