import { useEffect } from 'react';
import { settingsNow, settingsSettled } from '@aperio/shared';

import i18n, { detectSystemLanguage } from '../i18n';
import { useSettings } from '../state/useSettings';

/** Speak the language you chose. The window starts in the system's, and what is said
 *  early waits here until the choice is read. */
export async function speakChosenLanguage(): Promise<void> {
  await settingsSettled();
  const { language } = settingsNow();
  const chosen = language === 'system' ? detectSystemLanguage() : language;
  if (i18n.language !== chosen) await i18n.changeLanguage(chosen);
}

/** Speak it from the start on, and another as soon as you choose it, here or on another
 *  device. */
export function useChosenLanguage(): void {
  const { language } = useSettings();
  useEffect(() => {
    void speakChosenLanguage();
  }, [language]);
}
