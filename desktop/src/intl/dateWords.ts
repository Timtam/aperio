import { useTranslation } from 'react-i18next';

import { dateWords, type DateWords } from '@aperio/shared';

export type { DateWords };

/** How a date is written in the language of the app. */
export function useDateWords(): DateWords {
  const { i18n } = useTranslation();
  return dateWords(i18n.language);
}
