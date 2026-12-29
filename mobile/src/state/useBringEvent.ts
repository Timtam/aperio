import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';

import { bringEvent, type Became, type Bringing, type EventBrought } from '@aperio/shared';

import type { CalendarEvent } from '../api/calendar';
import { beginQuestions } from './askQuestion';
import { stepWriteWait, waitForRead } from './stepWriteWait';

/** Moves, copies and duplicates events; the screen says what became of it. `null` where you
 *  did not agree to what that loses, or something else is being asked. */
export function useBringEvent(): (
  event: CalendarEvent,
  bringing: Bringing,
) => Promise<Became<EventBrought> | null> {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useCallback(
    async (event, bringing) => {
      const asker = beginQuestions(t, language);
      if (asker === null) return null;
      const texts = {
        title: t('dialogs.stepWrite.title'),
        body: t('dialogs.stepWrite.reading'),
      };
      return bringEvent(event, bringing, t, language, asker, {
        read: (call) => waitForRead(texts, call),
        write: stepWriteWait,
      });
    },
    [t, language],
  );
}
