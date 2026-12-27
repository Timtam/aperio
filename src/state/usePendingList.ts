import { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { PendingChanges } from '@aperio/shared';

import { pendingChanges } from '../api/client';
import { useDateFormat } from '../intl/dateFormat';

/** The list of the pending changes, read again whenever it changed. `null` until
 *  it was read. */
export function usePendingList(): PendingChanges | null {
  const [list, setList] = useState<PendingChanges | null>(null);
  useEffect(() => {
    let reads = 0;
    let over = false;
    let stop: (() => void) | undefined;
    const read = () => {
      const mine = ++reads;
      pendingChanges()
        .then((changes) => {
          if (!over && mine === reads) setList(changes);
        })
        .catch((err) => console.warn('listing the pending changes failed', err));
    };
    read();
    listen('pending-changes', read)
      .then((end) => {
        if (over) end();
        else stop = end;
      })
      .catch((err) => console.warn('pending-changes listen failed', err));
    return () => {
      over = true;
      stop?.();
    };
  }, []);
  return list;
}

/** When a pending change goes, in words: today by the time alone. */
export function usePendingMoment(): (ms: number) => string {
  const fmt = useDateFormat();
  return useCallback(
    (ms: number) => {
      const at = new Date(ms);
      const isToday = at.toDateString() === new Date().toDateString();
      return fmt.format(at, isToday ? 'p' : 'PPp');
    },
    [fmt],
  );
}
