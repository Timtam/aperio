import { useCallback, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { askAndRemoveEvent } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { CalendarEvent } from '../api/types';
import { useDialogState } from './dialogStateContext';
import { useQuestions } from './useQuestions';

/**
 * Deleting an event from a calendar view, by the Delete key or the context menu.
 *
 * What is asked before, and what is said after, comes from the core
 * (`host_core::event_removal`). `tellsGuests` is what a menu entry said of them already.
 * The view renders `eventDeleteDialogs` once.
 */
export function useEventDeleteRequest(): {
  requestDelete: (event: CalendarEvent, tellsGuests?: boolean) => void;
  eventDeleteDialogs: ReactNode;
} {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  const { ask, questionDialog } = useQuestions();

  const requestDelete = useCallback(
    (event: CalendarEvent, tellsGuests?: boolean) => {
      const { language } = i18n;
      void askAndRemoveEvent(event, { ask, t, language, tellsGuests }).then((removal) => {
        if (removal == null) return;
        // One that failed may have landed in part, as a series cut short: the view reads
        // again either way (decision 277).
        invalidateData();
        announce(removal.said);
      });
    },
    [announce, ask, t, i18n, invalidateData],
  );

  return { requestDelete, eventDeleteDialogs: questionDialog };
}
