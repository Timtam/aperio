import { useEffect } from 'react';
import { useTranslation } from 'react-i18next';

import { setLanguage } from '../api/client';

/** Keep what the Rust side says itself, the tray's menu and a reminder's text, in the
 *  language of the window. */
export function useHostLanguage(): void {
  const { i18n } = useTranslation();
  useEffect(() => {
    void setLanguage(i18n.language).catch(() => {
      // Not running under Tauri: nobody else speaks.
    });
  }, [i18n.language]);
}
