import { useCallback, useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import {
  containerActions,
  type Became,
  type ContainerActions,
  type SourceKind,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useCalendarStore } from './calendarStoreContext';

/** What you do with calendars, lists, address books, sections and the small things beside
 *  them; the surface says what became of it. */
export function useContainerActions(): ContainerActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => containerActions(t, language), [t, language]);
}

/** What of the store is another afterwards. */
export type Shown = SourceKind | 'accounts' | 'labels';

/**
 * For a surface that has nothing else to do about it: what the store shows is read again,
 * also after a failure, as part of it may have landed (decision 277), and it is said.
 * `null` where a question was left without an answer.
 */
export function useTellContainer(): <T extends Became>(
  shown: Shown,
  acting: Promise<T | null>,
) => Promise<T | null> {
  const announce = useAnnouncer();
  const {
    refreshCalendars,
    refreshTaskLists,
    refreshContactLists,
    refreshAccounts,
    refreshColorLabels,
  } = useCalendarStore();
  return useCallback(
    async (shown, acting) => {
      const told = await acting;
      if (told === null) return null;
      const again = {
        calendars: refreshCalendars,
        // One can be a calendar at its provider too.
        tasks: () => Promise.all([refreshTaskLists(), refreshCalendars()]),
        contacts: refreshContactLists,
        accounts: refreshAccounts,
        labels: refreshColorLabels,
      }[shown];
      // What was done stands, whatever becomes of the look at it.
      await again().catch((err: unknown) => console.error(`${shown} are not read`, err));
      if (told.said !== '') announce(told.said);
      return told;
    },
    [
      announce,
      refreshCalendars,
      refreshTaskLists,
      refreshContactLists,
      refreshAccounts,
      refreshColorLabels,
    ],
  );
}
