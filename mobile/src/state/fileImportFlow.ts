// What a calendar file opens on the phone (DESIGN-file-import.md, I5): the
// editor for one appointment, the import list for more, a native notice where
// there is none.

import { Alert } from 'react-native';
import { readHomeForNew, type OpenedFile } from '@aperio/shared';

import { listCalendars } from '../api/calendar';
import type { RootStackParamList } from '../navigation/types';
import { newImportToken } from './importProgress';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** How a screen is opened from where the file came in. */
export type OpenScreen = (
  ...to:
    | [screen: 'EventEditor', params: RootStackParamList['EventEditor']]
    | [screen: 'FileImport', params: RootStackParamList['FileImport']]
) => void;

/** Show what is in a calendar file. */
export async function showFile(file: OpenedFile, t: Translate, open: OpenScreen): Promise<void> {
  const [only, ...others] = file.events;
  const importToken = newImportToken();
  if (!only) {
    Alert.alert(t('fileImport.dialogTitle'), file.said, [{ text: t('dialogs.close') }]);
  } else if (others.length > 0) {
    open('FileImport', { file, token: importToken });
  } else {
    const calendars = await listCalendars().catch(() => []);
    open('EventEditor', {
      eventId: null,
      calendarId: (await readHomeForNew('calendars', calendars)) ?? '',
      importFrom: only.event,
      importNote: file.said || null,
      importToken,
    });
  }
}

/** The filesystem path behind a picked file's URI: the plugin reads with
 *  `std::fs`, which knows no `file://` and no percent-escapes. */
export function pathOfPicked(uri: string): string {
  return uri.startsWith('file://') ? decodeURIComponent(uri.replace(/^file:\/\//, '')) : uri;
}

/** The file an "Open in" handed over as a URL (iOS): its path and the name
 *  the person knows it by — `null` for any URL that is no file, such as the
 *  OAuth callback. */
export function incomingFileOfUrl(url: string): { path: string; name: string } | null {
  if (!url.startsWith('file://')) return null;
  const path = pathOfPicked(url);
  const name = path.split('/').filter(Boolean).pop() ?? '';
  return name ? { path, name } : null;
}
