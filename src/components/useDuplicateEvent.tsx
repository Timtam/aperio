import { useCallback, useRef, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import type { CalendarEvent } from '../api/types';
import { useBringEvent } from '../state/useBringEvent';
import { useQuestions } from '../state/useQuestions';

/** Ctrl+D on an event, for a view of the calendar, which renders `duplicateDialog` once. */
export function useDuplicateEvent(): {
  duplicate: (event: CalendarEvent) => void;
  duplicateDialog: ReactNode;
} {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const bring = useBringEvent();
  const { begin, questionDialog } = useQuestions();
  // One at a time: a second Ctrl+D while the first is on its way would write it twice.
  const isRunning = useRef(false);
  const duplicate = useCallback(
    (event: CalendarEvent) => {
      if (isRunning.current) return;
      const { title } = event;
      const asker = begin(() => announce(t('actions.duplicateDropped', { title })));
      if (asker === null) return;
      isRunning.current = true;
      void bring(event, { way: 'duplicate' }, asker).finally(() => {
        isRunning.current = false;
      });
    },
    [announce, begin, bring, t],
  );
  return { duplicate, duplicateDialog: questionDialog };
}
