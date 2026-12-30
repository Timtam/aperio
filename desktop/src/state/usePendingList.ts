import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { onHostEvent, pendingChanges, type PendingList } from '@aperio/shared';

/** The list of the pending changes, read again whenever it changed. `null` until
 *  it was read. */
export function usePendingList(): PendingList | null {
  const { language } = useTranslation().i18n;
  const [list, setList] = useState<PendingList | null>(null);
  useEffect(() => {
    let reads = 0;
    let over = false;
    const read = () => {
      const mine = ++reads;
      pendingChanges(language)
        .then((changes) => {
          if (!over && mine === reads) setList(changes);
        })
        .catch((err) => console.warn('listing the pending changes failed', err));
    };
    read();
    const stop = onHostEvent('pending_changes', read);
    return () => {
      over = true;
      stop();
    };
  }, [language]);
  return list;
}
