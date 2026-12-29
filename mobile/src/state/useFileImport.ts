import { useCallback, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import * as DocumentPicker from 'expo-document-picker';
import { fileImportFormats, notOpened, openCalendarFile, type OpenedFile } from '@aperio/shared';

import type { RootStackScreenProps } from '../navigation/types';
import { pathOfPicked, showFile } from './fileImportFlow';

type Navigation = RootStackScreenProps<'Calendars'>['navigation'];

/**
 * Bring a calendar file in from the document picker (DESIGN-file-import.md,
 * I5): the calendar list's "Import appointments …". What is in it decides what
 * opens (`showFile`), as for a file shared from another app
 * (`IncomingFileImport`). Mirrors the desktop's `useFileImport`.
 */
export function useFileImport(navigation: Navigation): {
  importFromPicker: () => Promise<void>;
  busy: boolean;
} {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const [busy, setBusy] = useState(false);
  // A second tap before the render that disables the button opens no second
  // picker.
  const busyRef = useRef(false);

  const importFromPicker = useCallback(async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    const pick = async (): Promise<OpenedFile | null> => {
      // Without a filter the picker offers every file, and the plugin says
      // whether it reads the one picked.
      const formats = await fileImportFormats(language).catch(() => []);
      const types = [...new Set(formats.flatMap((format) => format.mime_types))];
      const picked = await DocumentPicker.getDocumentAsync({
        type: types.length > 0 ? types : '*/*',
        copyToCacheDirectory: true,
        multiple: false,
      });
      const asset = picked.canceled ? undefined : picked.assets[0];
      if (asset == null) return null;
      const from = { path: pathOfPicked(asset.uri) };
      return openCalendarFile({ name: asset.name, from }, t, language);
    };
    try {
      const file = await pick().catch((err: unknown) => notOpened(err, t));
      if (file) await showFile(file, t, (screen, params) => navigation.navigate(screen, params));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [language, t, navigation]);

  return { importFromPicker, busy };
}
