import { useEffect, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';

import {
  onHostEvent,
  say,
  syncFlag,
  syncStanding,
  watchSyncStanding,
  type SyncStanding,
} from '@aperio/shared';

import { announceAround } from '../a11y/speechHold';
import { notifyDataReload } from './cacheObserver';

/** How the sync stands; `null` until that is read. For what is drawn small: it is another
 *  with every round. */
export const useSyncStanding = (): SyncStanding | null =>
  useSyncExternalStore(watchSyncStanding, syncStanding);

/** What the settings tab flags of it. Only that, so that the shell is not drawn anew with
 *  every round: on iOS that takes the VoiceOver cursor away. */
export const useSyncFlag = (): number | '!' | undefined =>
  useSyncExternalStore(watchSyncStanding, syncFlag);

/** What follows from a round, whoever started it. Mount once at the root. */
export function useSyncNews(): void {
  const { t, i18n } = useTranslation();
  useEffect(
    () =>
      onHostEvent('sync_status', ({ said, urgent, report }) => {
        // Speech cuts VoiceOver short here: only what somebody has to know is said. The
        // header button shows the rest.
        if (urgent) announceAround(say(said, t, i18n.language));
        // What a round brings goes to the store of this device, and no cache tells of it.
        if (report != null && report.applied > 0) notifyDataReload();
      }),
    [t, i18n],
  );
}
