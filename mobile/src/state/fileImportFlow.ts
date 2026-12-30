// What a calendar file opens on the phone (DESIGN-file-import.md, I5): the
// editor for one appointment, the import list for more, a native notice where
// there is none.

import { Alert } from 'react-native';
import type { OpenedFile } from '@aperio/shared';

import type { RootStackParamList } from '../navigation/types';
import { openEventEditor } from './eventEditors';
import { newImportToken } from './importProgress';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** How a screen is opened from where the file came in. */
export type OpenScreen = (
  ...to:
    | [screen: 'EventEditor', params: RootStackParamList['EventEditor']]
    | [screen: 'FileImport', params: RootStackParamList['FileImport']]
) => void;

/** Show what is in a calendar file. */
export async function showFile(
  file: OpenedFile,
  words: { t: Translate; language: string },
  open: OpenScreen,
): Promise<void> {
  const { t } = words;
  const [only, ...others] = file.events;
  if (!only) {
    Alert.alert(t('fileImport.dialogTitle'), file.said, [{ text: t('dialogs.close') }]);
  } else if (others.length > 0) {
    open('FileImport', { file, token: newImportToken() });
  } else {
    const importNote = file.said || null;
    const go = (params: RootStackParamList['EventEditor']) => open('EventEditor', params);
    await openEventEditor({ opens: 'file', item: only.event }, words, go, { importNote });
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
