import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ALL_SIGNATURES,
  asksIfNeeded,
  calendarSettings,
  errorMessage,
  setDefaultReminders,
  setForCalendar,
  setSound,
  signatures,
  soundKey,
  sounds,
  type Asker,
  type CalendarSetting,
  type CalendarSettings,
  type Look,
  type PlacedReminder,
  type Signature,
  type SoundConfig,
  type SoundOf,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useAllKept, useKept } from './useKept';

// What is set for a calendar, your signatures and the sounds you chose, as the
// desktop shows them (`shared/calendarSettings.ts`).

/** What is set for a calendar. */
export const useCalendarSettings = (calendarId: string | null): Look<CalendarSettings> =>
  useKept(calendarSettings, calendarId || null);

/** The same for several calendars: ask what is answered while you draw. */
export const useSettingsOfCalendars = (
  calendarIds: readonly string[],
): ((calendarId: string) => Look<CalendarSettings>) => useAllKept(calendarSettings, calendarIds);

/** Your signatures. */
export function useSignatures(): { signatures: readonly Signature[]; loading: boolean } {
  const { value, loading } = useKept(signatures, ALL_SIGNATURES);
  return { signatures: value ?? NONE, loading };
}
const NONE: readonly Signature[] = [];

/** The signature a new appointment of this calendar starts with: `null` for none,
 *  `undefined` until that is known. */
export function useBoundSignature(calendarId: string | null): Signature | null | undefined {
  const { signatures: all, loading } = useSignatures();
  const settings = useCalendarSettings(calendarId);
  if (loading || settings.loading) return undefined;
  return all.find((one) => one.id === settings.value?.signature) ?? null;
}

/** Say what could not be stored: what is shown is as it was. */
function useStoring(): (storing: Promise<unknown>) => void {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  return useCallback(
    (storing) =>
      void storing.catch((err: unknown) =>
        announce(t('dialogs.settings.notSaved', { reason: errorMessage(err) })),
      ),
    [announce, t],
  );
}

/** Set one thing of a calendar anew. */
export function useSetForCalendar(): (calendarId: string, change: CalendarSetting) => void {
  const store = useStoring();
  return useCallback(
    (calendarId, change) => store(setForCalendar(calendarId, change)),
    [store],
  );
}

/** Set what a calendar reminds you of; `begin` starts to ask, where it has to. */
export function useSetDefaultReminders(
  begin: () => Asker | null,
): (calendarId: string, to: PlacedReminder[]) => void {
  const store = useStoring();
  return useCallback(
    (calendarId, to) => store(setDefaultReminders(calendarId, to, asksIfNeeded(begin))),
    [store, begin],
  );
}

/** The sound set for something, `null` where it takes the one of what it belongs to. */
export function useSound(of: SoundOf | null): {
  value: SoundConfig | null;
  loading: boolean;
  save: (next: SoundConfig | null) => void;
} {
  const store = useStoring();
  const key = of === null ? null : soundKey(of);
  const { value, loading } = useKept(sounds, key);
  const save = useCallback(
    (next: SoundConfig | null) => {
      if (key !== null) store(setSound(JSON.parse(key) as SoundOf, next));
    },
    [key, store],
  );
  return { value: value ?? null, loading, save };
}
