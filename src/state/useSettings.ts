import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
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

import { useAnnouncer } from '../a11y/announcerContext';

/** What you set, to draw by. */
export const useSettings = (): Settings => useSyncExternalStore(onSettings, settingsNow);

/** What you set, as the host reckons with it: for what is read from it. */
export const useStoredSettings = (): Settings =>
  useSyncExternalStore(onSettings, settingsStored);

/** Whether the settings were read. */
export const useSettingsKnown = (): boolean => useSyncExternalStore(onSettings, settingsKnown);

/** In a panel of the settings: say that another device changed one of them. What a
 *  control shows would otherwise be another without a word, maybe the one you have your
 *  hands on. */
export function useSayWhatWasBrought(): void {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const brought = useSyncExternalStore(onSettings, settingsBrought);
  const said = useRef(brought);
  useEffect(() => {
    if (said.current === brought) return;
    said.current = brought;
    announce(t('dialogs.tasks.changedElsewhere'));
  }, [announce, brought, t]);
}

/** Set one of the settings, and say what its control does not show: what else
 *  moved with it, or that it could not be stored. `done` is said where it was. */
export function useSetSetting(): (change: SettingChange, done?: string) => void {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  return useCallback(
    (change, done) => {
      void changeSetting(change).then(
        (besides) => {
          const said = [say(besides, t, i18n.language), done].filter(Boolean).join(' ');
          if (said) announce(said);
        },
        (err: unknown) => announce(t('dialogs.settings.notSaved', { reason: errorMessage(err) })),
      );
    },
    [announce, i18n.language, t],
  );
}
