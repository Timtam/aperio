import { useMemo, useSyncExternalStore } from 'react';
import {
  homesOf,
  lastUsedNow,
  offersHidden,
  onLastUsed,
  type HomeKind,
  type Homes,
} from '@aperio/shared';

import { useSettings } from './useSettings';

/** The listed calendars, or task lists, as places for an item (`shared/homes.ts`); `shown`
 *  are those this device shows. */
export function useHomes<H extends { id: string; read_only: boolean }>(
  kind: HomeKind,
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
