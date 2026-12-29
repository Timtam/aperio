import { useCallback, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { dropEvent as takeThere } from '@aperio/shared';

import { useAnnouncer } from '../../a11y/announcerContext';
import type { CalendarEvent } from '../../api/types';
import { useDialogState } from '../../state/dialogStateContext';
import { useQuestions } from '../../state/useQuestions';

/**
 * An event let go on a day, or on a time of it, in the day, week and month planners. `minute`
 * is `null` for the day alone: a month cell, the all-day lane, a list without hours.
 *
 * One drop after the other: what is asked about the second must not hide the question about
 * the first. The person dropped it, so whatever becomes of it is said. The view renders
 * `questionDialog` once.
 */
export function useEventDrop(): {
  dropEvent: (event: CalendarEvent, day: string, minute: number | null) => void;
  questionDialog: ReactNode;
} {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  const { inTurn, questionDialog } = useQuestions();
  const dropEvent = useCallback(
    (event: CalendarEvent, day: string, minute: number | null) => {
      void inTurn(
        async (asker) => {
          const told = await takeThere(event, { day, minute }, t, language, asker);
          // Let go where it was.
          if (told === null || told.said === '') return;
          // Also after a failure: part of it may stand (277).
          invalidateData();
          announce(told.said);
        },
        () => announce(t('actions.moveDropped', { title: event.title })),
      );
    },
    [announce, inTurn, invalidateData, language, t],
  );
  return { dropEvent, questionDialog };
}
