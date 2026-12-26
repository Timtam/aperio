import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { Alert } from 'react-native';

import { duplicateAnew } from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/calendar';
import { askNative } from '../components/askNative';
import type { AfterWrite } from './afterWrite';
import { moveOrCopyEvent, prepareWrite } from './moveActions';
import { stepWriteWait, waitForRead } from './stepWriteWait';
import { withWaiting } from './waitingWords';
import { whenAlertCanShow } from './whenAlertCanShow';

/** One at a time, in whichever list: a second press while the first still reads
 *  or writes would write the series twice, and a switch between day, week and
 *  month puts a new list in the place of the one that was pressed in. */
let running = false;

/**
 * "Duplicate" on an appointment in the phone's calendar lists: the desktop's
 * Ctrl+D (`duplicateAnew`), its question as a native pop-up. `after` is what
 * the list does with the result (`useAfterWrite`). A copy that may stand
 * although it failed is said in a pop-up too: the line above the list goes
 * with the next swipe, and nobody may miss that one.
 */
export function useDuplicateEvent(
  calendars: readonly Calendar[],
  after: AfterWrite,
): (event: CalendarEvent) => void {
  const { t } = useTranslation();
  return useCallback(
    (event: CalendarEvent) => {
      if (running) return;
      running = true;
      const calendar = calendars.find((c) => c.id === event.calendar_id);
      const waiting = {
        title: t('dialogs.stepWrite.title'),
        body: t('dialogs.stepWrite.reading'),
      };
      void duplicateAnew<CalendarEvent>(event, calendar, {
        t,
        prepare: (row, as) => waitForRead(waiting, () => prepareWrite(row, as)),
        ask: async (question) => {
          // The read before it may have lasted until another app is in front,
          // where iOS loses an alert and this one would never be answered.
          await whenAlertCanShow();
          return askNative(question, t('dialogs.confirm.cancel'), question.destructive);
        },
        copy: (row, prepared) =>
          moveOrCopyEvent(row, prepared.row.calendar_id, 'copy', 'series', {
            wait: stepWriteWait,
            target: calendar,
            source: calendar,
            prepared,
          }),
        reload: after.reload,
        landed: async (sentence, created) =>
          after.written(await withWaiting(sentence, [created], t)),
        failed: (sentence, stands) => {
          if (!stands) {
            after.failed(sentence);
            return;
          }
          const close = { text: t('dialogs.close'), style: 'cancel' } as const;
          void whenAlertCanShow().then(() =>
            Alert.alert(event.title, sentence, [close], { cancelable: true }),
          );
        },
      }).finally(() => {
        running = false;
      });
    },
    [after, calendars, t],
  );
}
