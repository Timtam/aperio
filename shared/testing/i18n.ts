import { createInstance } from 'i18next';

import de from '@aperio/locales/de/translation.json';
import en from '@aperio/locales/en/translation.json';

/** The words of both languages, in German until a test asks otherwise. */
const i18n = createInstance();
void i18n.init({
  resources: { de: { translation: de }, en: { translation: en } },
  lng: 'de',
  fallbackLng: 'en',
  interpolation: { escapeValue: false },
});

export default i18n;
