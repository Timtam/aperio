import { useEffect, useState } from 'react';

import { askForEarlier, NO_OFFERS, type EarlierItems, type Offers } from '@aperio/shared';

/** Turns the letters of a burst into one question. */
const PAUSE_MS = 200;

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
