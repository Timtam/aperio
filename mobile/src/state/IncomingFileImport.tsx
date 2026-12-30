import { useEffect } from 'react';
import { AppState, Platform } from 'react-native';
import * as Linking from 'expo-linking';
import { errorMessageText, errorWireText, openCalendarFile, type OpenedFile } from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';
import i18n from '../../i18n';
import { logLine } from '../api/logs';
import { navigateNested, whenNavigationReady } from '../navigation/navigationRef';
import { incomingFileOfUrl, showFile, type OpenScreen } from './fileImportFlow';

// As the app speaks when a file arrives.
const t = (key: string, values?: Record<string, unknown>) => i18n.t(key, values);

/**
 * A calendar file shared into Aperio or opened in it from another app
 * (DESIGN-file-import.md, I5): iOS hands an "Open in" to Linking as a
 * `file://` URL — at launch, or while the app runs —; Android hands a share
 * or an "open with" to the activity as an intent, which the native module
 * copies into the cache (`takeIncomingFileJson`), read at launch and on every
 * return to the foreground. Either opens what the file holds in the calendar
 * tab, as the calendar list's "Import appointments …" does, each import a
 * route of its own.
 *
 * Without an appointment there is a native alert: it presents over whatever is
 * open, a sheet included, where a modal rendered at the root cannot on iOS.
 */
export function IncomingFileImport() {
  useEffect(() => {
    const show = async (read: () => Promise<OpenedFile>) => {
      await whenNavigationReady();
      const open: OpenScreen = (screen, params) => navigateNested('CalendarTab', screen, params);
      await showFile(await read(), { t, language: i18n.language }, open);
    };
    const present = ({ path, name }: { path: string; name: string }) =>
      show(() => openCalendarFile({ name, from: { path } }, t, i18n.language));

    if (Platform.OS === 'ios') {
      const open = (url: string | null) => {
        const file = url ? incomingFileOfUrl(url) : null;
        if (!file) return;
        // Taken: Expo's record of the last link must not hand it out again.
        Linking.clearInitialURL();
        void present(file);
      };
      // The file that opened the app, from Expo's record (see
      // ReminderTapRouter: a window that connects to an Aperio already
      // running brings its link only there).
      open(Linking.getLinkingURL());
      const subscription = Linking.addEventListener('url', ({ url }) => open(url));
      return () => subscription.remove();
    }
    const take = () => {
      CalFfi.takeIncomingFileJson()
        .then((json) => {
          if (json) void present(JSON.parse(json) as { path: string; name: string });
        })
        .catch((err: unknown) => {
          // A file that could not be opened: the error names it.
          void logLine('warn', `taking a shared calendar file failed: ${errorWireText(err)}`);
          const reason = t('fileImport.reason.notOpened');
          const said = t('fileImport.failed', { file: errorMessageText(err), reason });
          void show(async () => ({ events: [], said, inVain: true }));
        });
    };
    take();
    const subscription = AppState.addEventListener('change', (state) => {
      if (state === 'active') take();
    });
    return () => subscription.remove();
  }, []);

  return null;
}
