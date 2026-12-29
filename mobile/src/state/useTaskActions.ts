import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { taskActions, type Asker, type TaskActions } from '@aperio/shared';

import { beginQuestions } from './askQuestion';

/** What you do with tasks. `begin` gives the way to ask
 *  about one, and `null` while something else is being asked. */
export function useTaskActions(): TaskActions & { begin: () => Asker | null } {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(
    () => ({
      ...taskActions(t, language),
      begin: () => beginQuestions(t, language),
    }),
    [t, language],
  );
}
