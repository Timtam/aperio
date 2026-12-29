import { useCallback, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ALL_SIGNATURES,
  calendarSettings,
  errorMessage,
  setForCalendar,
  setSound,
  signatures,
  soundKey,
  sounds,
  type CalendarSetting,
  type CalendarSettings,
  type Kept,
  type Look,
  type Signature,
  type SoundConfig,
  type SoundOf,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';

// What is set for a calendar, your signatures and the sounds you chose, as the
// desktop shows them (`shared/calendarSettings.ts`).

/** What is kept under `key`, to draw by; of no key nothing. */
function useKept<T>(store: Kept<T>, key: string | null): Look<T> {
  const watch = useCallback(
    (listener: () => void) => (key === null ? () => {} : store.watch([key], listener)),
    [store, key],
  );
  return useSyncExternalStore(watch, () => (key === null ? NOTHING : store.look(key)));
}
const NOTHING: Look<never> = { value: undefined, loading: false };

/** What is set for a calendar. */
export const useCalendarSettings = (calendarId: string | null): Look<CalendarSettings> =>
  useKept(calendarSettings, calendarId || null);

/** The same for several calendars: ask what is answered while you draw. */
export function useSettingsOfCalendars(
  calendarIds: readonly string[],
): (calendarId: string) => Look<CalendarSettings> {
  const all = JSON.stringify(calendarIds);
  const watch = useCallback(
    (listener: () => void) => calendarSettings.watch(JSON.parse(all) as string[], listener),
    [all],
  );
  useSyncExternalStore(watch, calendarSettings.version);
  return calendarSettings.look;
}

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
