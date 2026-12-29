import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { Alert } from 'react-native';

import type { CalendarEvent } from '../api/calendar';
import type { AfterWrite } from './afterWrite';
import { useBringEvent } from './useBringEvent';
import { whenAlertCanShow } from './whenAlertCanShow';

/** One at a time, in whichever list: a second press while the first is on its way would write
 *  the event twice, and a switch between day, week and month puts a new list in the place of
 *  the one that was pressed in. */
let isRunning = false;

/** "Duplicate" on an event in the phone's calendar lists. `after` is what the list does with
 *  the result (`useAfterWrite`). */
export function useDuplicateEvent(after: AfterWrite): (event: CalendarEvent) => void {
  const { t } = useTranslation();
  const bring = useBringEvent();
  return useCallback(
    async (event: CalendarEvent) => {
      if (isRunning) return;
      isRunning = true;
      const told = await bring(event, { way: 'duplicate' });
      isRunning = false;
      if (told === null) return;
      after.reload();
      if (told.stands !== 'partly') {
        (told.stands === 'whole' ? after.written : after.failed)(told.said);
        return;
      }
      // The line above the list goes with the next swipe, and nobody may miss this one: done
      // again, it would stand there twice.
      await whenAlertCanShow();
      const close = { text: t('dialogs.close'), style: 'cancel' } as const;
      Alert.alert(event.title, told.said, [close], { cancelable: true });
    },
    [after, bring, t],
  );
}
