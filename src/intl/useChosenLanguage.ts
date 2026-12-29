import { useEffect } from 'react';

import i18n, { detectSystemLanguage } from '../i18n';
import { useSettings } from '../state/useSettings';

/** Speak the language you chose, here or on another device. The window starts in the
 *  system's, and stays with that until the choice is read. */
export function useChosenLanguage(): void {
  const { language } = useSettings();
  useEffect(() => {
    const chosen = language === 'system' ? detectSystemLanguage() : language;
    if (i18n.language !== chosen) void i18n.changeLanguage(chosen);
  }, [language]);
}
