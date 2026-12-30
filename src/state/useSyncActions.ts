import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { syncActions, type SyncActions } from '@aperio/shared';

/** What you do with the sync; the surface says what became of it. */
export function useSyncActions(): SyncActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => syncActions(t, language), [t, language]);
}
