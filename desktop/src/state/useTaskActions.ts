import { useCallback, useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { taskActions, type TaskActions, type TaskTold } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useDialogState } from './dialogStateContext';

/** What you do with tasks; the surface says what became of it. */
export function useTaskActions(): TaskActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => taskActions(t, language), [t, language]);
}

/**
 * For a surface that has nothing else to do about it: the views read again, also after a
 * failure, as part of it may have landed (decision 277), and it is said.
 */
export function useTellTask(): (acting: Promise<TaskTold | null>) => Promise<TaskTold | null> {
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  return useCallback(
    async (acting) => {
      const told = await acting;
      if (told === null) return null;
      invalidateData();
      if (told.said !== '') announce(told.said);
      return told;
    },
    [announce, invalidateData],
  );
}
