import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { IMPORT_MAX_BYTES, skippedSentence } from '@aperio/shared';

import { traceFocus } from '../a11y/focusTrace';
import {
  applyInvitationReplies,
  fileImportFormats,
  readImportContent,
  readImportFile,
} from '../api/client';
import type { FileImport } from '../api/types';
import type { FileImportOutcome } from './DialogState';
import { useDialogState } from './dialogStateContext';

/** How long a file import's focus trace runs: through the file picker, the
 *  editor or list, and back to the view. */
const FOCUS_TRACE_MS = 3 * 60 * 1000;

/**
 * Bring a calendar file in (DESIGN-file-import.md): from the open dialog
 * (the toolbar's "Import …", Ctrl+O) or dropped on the window.
 *
 * What a plugin read decides what opens: one appointment fills the event
 * editor, as it stands, with the import's note as its first stop — the editor
 * itself decides, per calendar, whether an invitation keeps its people (I6);
 * more than one, none, or a failure open the import dialog. A reply file's
 * answers are entered at their meetings first, and the dialog says what
 * became of each (DESIGN-invitation-file.md, stage 6).
 */
export function useFileImport(): {
  importFromDisk: () => Promise<void>;
  importDropped: (file: File) => Promise<void>;
} {
  const { t } = useTranslation();
  const { openEventDialog, openFileImport } = useDialogState();

  const present = useCallback(
    (fileName: string, outcome: FileImportOutcome) => {
      if ('read' in outcome && outcome.read.events.length === 1) {
        openEventDialog(null, {
          importFrom: outcome.read.events[0],
          importNote: skippedSentence(outcome.read.skipped, t),
        });
        return;
      }
      if ('failed' in outcome) {
        // The sentence names the kind of failure; the plugin's own words, a
        // parser's English, belong in the log.
        // eslint-disable-next-line no-console
        console.warn('reading a file for an import failed', outcome.failed);
      }
      openFileImport(fileName, outcome);
    },
    [t, openEventDialog, openFileImport],
  );

  const importFromDisk = useCallback(async () => {
    traceFocus('import', FOCUS_TRACE_MS);
    let path: string | string[] | null;
    try {
      const formats = await fileImportFormats();
      const extensions = [...new Set(formats.flatMap((format) => format.extensions))];
      path = await openFileDialog({
        multiple: false,
        directory: false,
        title: t('fileImport.dialogTitle'),
        filters:
          extensions.length === 0
            ? []
            : [
                { name: t('fileImport.filterAll'), extensions },
                ...formats.map((format) => ({
                  name: format.name,
                  extensions: format.extensions,
                })),
              ],
      });
    } catch (err) {
      present('', { failed: err });
      return;
    }
    if (typeof path !== 'string') return; // cancelled
    const fileName = path.split(/[\\/]/).pop() ?? path;
    let read: FileImport;
    try {
      read = await readImportFile(path);
    } catch (err) {
      present(fileName, { failed: err });
      return;
    }
    present(fileName, await withAnswers(read));
  }, [t, present]);

  const importDropped = useCallback(
    async (file: File) => {
      traceFocus('import', FOCUS_TRACE_MS);
      let read: FileImport;
      try {
        // At most one byte past what an import reads: the host still calls a
        // larger file too large, or not a kind it reads, without the whole of
        // it read, inflated and sent first.
        const content = toBase64(await readBytes(file.slice(0, IMPORT_MAX_BYTES + 1)));
        read = await readImportContent(file.name, content);
      } catch (err) {
        present(file.name, { failed: err });
        return;
      }
      present(file.name, await withAnswers(read));
    },
    [present],
  );

  return { importFromDisk, importDropped };
}

/** A read file, with its guests' answers entered at their meetings first
 *  when it is a reply file. A failure to enter them is said, not thrown: the
 *  file was read. */
export async function withAnswers(read: FileImport): Promise<FileImportOutcome> {
  if (read.replies.length === 0) return { read };
  try {
    return { read, answered: await applyInvitationReplies(read.replies) };
  } catch (err) {
    // eslint-disable-next-line no-console
    console.warn('entering the answers of a reply file failed', err);
    return { read, answerFailed: err };
  }
}

/** A dropped file's bytes. `FileReader` rather than `Blob.arrayBuffer()`,
 *  which not every engine the tests run in has. */
function readBytes(file: Blob): Promise<Uint8Array> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
    reader.onerror = () => reject(reader.error);
    reader.readAsArrayBuffer(file);
  });
}

/** Bytes as base64, in chunks: `String.fromCharCode` over a whole calendar
 *  export would overflow the call stack. */
export function toBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let at = 0; at < bytes.length; at += chunk) {
    binary += String.fromCharCode(...bytes.subarray(at, at + chunk));
  }
  return btoa(binary);
}
