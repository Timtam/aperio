import { useEffect } from 'react';
import { onSettings, settingsSettled } from '@aperio/shared';

import i18n, { detectSystemLanguage } from '../../i18n';

/** Speak the language you chose. The app starts in the device's, and what is said
 *  early waits here until the choice is read. */
export async function speakChosenLanguage(): Promise<void> {
  const { language } = await settingsSettled();
  const chosen = language === 'system' ? detectSystemLanguage() : language;
  if (i18n.language !== chosen) await i18n.changeLanguage(chosen);
}

/** Speak it from the start on, and another as soon as you choose it, here or on another
 *  device. For the root of the app, which is not drawn again for a setting: that would
 *  take the cursor of the screen reader from where it is. */
export function useChosenLanguage(): void {
  useEffect(() => {
    void speakChosenLanguage();
    return onSettings(() => void speakChosenLanguage());
  }, []);
}
