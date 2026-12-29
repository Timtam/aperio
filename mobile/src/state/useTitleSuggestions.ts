import { useEffect, useState } from 'react';

import { askForEarlier, NO_OFFERS, type EarlierItems, type Offers } from '@aperio/shared';

/** Long enough to sit out a spoken phrase: iOS reports what it recognizes of a dictation all
 *  the time, and a shorter wait asked, and drew anew, several times into each of them. */
const PAUSE_MS = 500;

/** The earlier events or tasks to offer while a title is typed. Only for a new one
 *  (`enabled`): an item that exists is not offered an older version of itself. */
export function useTitleSuggestions<K extends keyof EarlierItems>(
  title: string,
  kind: K,
  enabled: boolean,
): Offers<K> {
  const [offers, setOffers] = useState<Offers<K>>(NO_OFFERS);
  useEffect(
    () => askForEarlier(kind, enabled ? title : '', PAUSE_MS, setOffers),
    [title, kind, enabled],
  );
  return offers;
}
