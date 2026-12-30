import { useFocusEffect } from '@react-navigation/native';
import { useCallback, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { hostCall, readErrorMessage, type SyncPage } from '@aperio/shared';

import { useSyncStanding } from './useSyncStanding';

/** Where this device syncs, and where it could. */
export interface OpenSyncPage {
  /** `null` until it is read, and where it cannot be. */
  page: SyncPage | null;
  /** Why it cannot. */
  loadError: string | null;
  /** Through once what it answers is shown. */
  readAgain: () => Promise<void>;
}

/** The page of the sync, read each time the screen comes to the front: what the accounts are
 *  may be another since. Mirrors the desktop's. */
export function useSyncPage(): OpenSyncPage {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const standing = useSyncStanding();
  const [read, setRead] = useState<Omit<OpenSyncPage, 'readAgain'>>({
    page: null,
    loadError: null,
  });
  // A read that a later one overtook is older than what is shown.
  const begun = useRef(0);
  const shown = useRef(0);
  const readAgain = useCallback(async () => {
    const mine = ++begun.current;
    const next = await hostCall('sync_page', { lang: language }).then(
      (page) => ({ page, loadError: null }),
      (err: unknown) => ({ page: null, loadError: readErrorMessage(err, t) }),
    );
    if (mine < shown.current) return;
    shown.current = mine;
    setRead(next);
  }, [language, t]);
  const configured = standing?.configured;
  const lastErrorCode = standing?.last_error_code;
  useFocusEffect(
    useCallback(() => {
      void readAgain();
      // Whether anything syncs, and why not, is part of what it says.
      void [configured, lastErrorCode];
    }, [readAgain, configured, lastErrorCode]),
  );
  return { ...read, readAgain };
}
