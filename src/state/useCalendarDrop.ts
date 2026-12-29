import { useCallback, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { seriesIdOf } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { CalendarEvent } from '../api/types';
import { onTheirWay } from './onTheirWay';
import { useBringEvent } from './useBringEvent';
import { useQuestions } from './useQuestions';

const goes = onTheirWay<CalendarEvent, string>(
  (event) => event.calendar_id,
  (at, to) => at === to,
);

/** What a drop of an event on a calendar does: a series goes as a whole. The caller renders
 *  `questionDialog` once. */
export function useCalendarDrop(): {
  drop: (event: CalendarEvent, calendarId: string) => void;
  questionDialog: ReactNode;
} {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const bring = useBringEvent();
  const { inTurn, questionDialog } = useQuestions();
  const drop = useCallback(
    (event: CalendarEvent, calendarId: string) => {
      const key = JSON.stringify([event.calendar_id, seriesIdOf(event)]);
      goes(key, event, calendarId, async (now) => {
        let there = now;
        await inTurn(
          async (asker) => {
            const told = await bring(now, { way: 'move', into: calendarId }, asker);
            there = told?.answer?.event ?? now;
          },
          () => announce(t('actions.moveDropped', { title: event.title })),
        );
        return there;
      });
    },
    [announce, bring, inTurn, t],
  );
  return { drop, questionDialog };
}
