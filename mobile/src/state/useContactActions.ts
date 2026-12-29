import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { contactActions, type Asker, type ContactActions } from '@aperio/shared';

import { beginQuestions } from './askQuestion';

/** What you do with contacts. `begin` gives the way to ask
 *  about one, and `null` while something else is being asked. */
export function useContactActions(): ContactActions & { begin: () => Asker | null } {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(
    () => ({
      ...contactActions(t, language),
      begin: () => beginQuestions(t, language),
    }),
    [t, language],
  );
}
