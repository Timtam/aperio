import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { accountActions, type AccountActions } from '@aperio/shared';

import { browserSignIn } from '../api/browserSignIn';

/** What you do with accounts; the surface says what became of it. */
export function useAccountActions(): AccountActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => accountActions(t, language, browserSignIn(language)), [t, language]);
}
