import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo } from 'react-native';

import { accountActions, signInOnPage, type AccountActions } from '@aperio/shared';

import { openSignInPage } from '../api/oauth';

/** What you do with accounts; the screen says what became of it. */
export function useAccountActions(): AccountActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => {
    const open = (url: string) => {
      // The screen goes to the browser, which a screen reader does not say by itself.
      AccessibilityInfo.announceForAccessibility(t('mobile.oauthConnecting'));
      return openSignInPage(url);
    };
    return accountActions(t, language, signInOnPage(open, language));
  }, [t, language]);
}
