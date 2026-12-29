import type { NativeStackNavigationProp } from '@react-navigation/native-stack';
import { useCallback, useEffect, useState } from 'react';

import { localDateKey } from '@aperio/shared';

import { listCalendars, type Calendar } from '../api/calendar';
import { useHomes } from '../state/useHomes';
import { useShown } from '../state/visibility';
import type { RootStackParamList } from '../navigation/types';

// "New event on this day" — the create flow shared by the CalendarActions
// toolbar button, the day headers' custom actions and the calendar screens'
// VoiceOver MAGIC TAP (two-finger double-tap on the screen root): the event
// quick-add, anchored on that day, on the calendar where something new goes.
// Lives in its own file (not CalendarActions.tsx) per the react-refresh
// only-export-components rule.

export function useNewEventOnDay(
  navigation: NativeStackNavigationProp<RootStackParamList>,
  anchorDay: Date,
): { addEvent: () => void; addEventOnDay: (dayKey: string) => void; enabled: boolean } {
  const [calendars, setCalendars] = useState<Calendar[]>([]);

  // Refresh the calendar list on focus (calendars can be added/removed on the
  // Calendars screen and on other devices via sync).
  useEffect(() => {
    const read = () =>
      void listCalendars()
        .then(setCalendars)
        .catch(() => setCalendars([]));
    const unsubscribe = navigation.addListener('focus', read);
    read();
    return unsubscribe;
  }, [navigation]);

  const shown = useShown('calendars', calendars).ids;
  const home = useHomes('calendars', calendars, shown).forNew();

  const addEventOnDay = useCallback(
    (dayKey: string) => {
      if (home === null) return;
      // → the event quick-add (expands to the full editor via "More details …").
      navigation.navigate('QuickAddEvent', { calendarId: home, anchor: dayKey });
    },
    [home, navigation],
  );
  const addEvent = useCallback(
    () => addEventOnDay(localDateKey(anchorDay)),
    [addEventOnDay, anchorDay],
  );

  return { addEvent, addEventOnDay, enabled: home !== null };
}
