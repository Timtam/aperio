import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo } from 'react-native';
import { useIsFocused } from '@react-navigation/native';
import {
  changeSetting,
  errorMessage,
  onSettings,
  say,
  settingsBrought,
  settingsKnown,
  settingsNow,
  settingsStored,
  type SettingChange,
  type Settings,
} from '@aperio/shared';

import { sayAfterFocusMoveEverywhere } from '../a11y/said';

/** What you set, to draw by. */
export const useSettings = (): Settings => useSyncExternalStore(onSettings, settingsNow);

/** What you set, as the host reckons with it: for what is read from it. */
export const useStoredSettings = (): Settings =>
  useSyncExternalStore(onSettings, settingsStored);

/** Whether the settings were read. */
export const useSettingsKnown = (): boolean => useSyncExternalStore(onSettings, settingsKnown);

/** Set one of the settings, and say what its control does not show: what else moved
 *  with it, or that it could not be stored. `done` is said where it was. A picker that
 *  closes hands the focus back first, and its read-out would cut the sentence off. */
export function useSetSetting(): (change: SettingChange, done?: string) => void {
  const { t, i18n } = useTranslation();
  // Only the latest change has something to say, and nothing once the screen is left.
  const latest = useRef(0);
  const unsaid = useRef(() => {});
  useEffect(
    () => () => {
      latest.current += 1;
      unsaid.current();
    },
    [],
  );
  return useCallback(
    (change, done) => {
      const mine = (latest.current += 1);
      unsaid.current();
      void changeSetting(change).then(
        (besides) => {
          if (mine !== latest.current) return;
          const said = [say(besides, t, i18n.language), done].filter(Boolean).join(' ');
          unsaid.current = sayAfterFocusMoveEverywhere(said);
        },
        (err: unknown) =>
          void sayAfterFocusMoveEverywhere(
            t('dialogs.settings.notSaved', { reason: errorMessage(err) }),
          ),
      );
    },
    [i18n.language, t],
  );
}

/** On a screen of the settings: say that another device changed one of them. What a
 *  control shows would otherwise be another without a word. */
export function useSayWhatWasBrought(): void {
  const { t } = useTranslation();
  const focused = useIsFocused();
  const brought = useSyncExternalStore(onSettings, settingsBrought);
  const said = useRef(brought);
  useEffect(() => {
    if (said.current === brought) return;
    said.current = brought;
    if (focused) AccessibilityInfo.announceForAccessibility(t('dialogs.tasks.changedElsewhere'));
  }, [brought, focused, t]);
}
