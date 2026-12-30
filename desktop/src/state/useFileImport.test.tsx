import { readFileSync } from 'node:fs';

import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderHook } from '@testing-library/react';

import { inFile, opened } from '@aperio/shared/testing/fileImport';

/**
 * Bringing a file in (DESIGN-file-import.md): the open dialog filters by the
 * formats the plugins read; one appointment opens the editor on it, several,
 * none or a failure open the import dialog; a dropped file is read from its
 * bytes.
 */

const h = vi.hoisted(() => ({
  answer: null as unknown,
  fails: null as unknown,
  openDialog: vi.fn(),
  openEventEditor: vi.fn(),
  openFileImport: vi.fn(),
}));
const FORMATS = vi.hoisted(() => [
  { name: 'iCalendar-Datei (.ics)', extensions: ['ics', 'ical'], mime_types: ['text/calendar'] },
]);
const invokeMock = vi.hoisted(() =>
  vi.fn(async (command: string, _taken?: unknown): Promise<unknown> => {
    if (command === 'file_import_formats') return FORMATS;
    if (h.fails) throw h.fails;
    return h.answer;
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: h.openDialog }));
// Its own test covers the focus trace; here it would only write to the output.
vi.mock('../a11y/focusTrace', () => ({ traceFocus: () => {} }));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({ openEventEditor: h.openEventEditor, openFileImport: h.openFileImport }),
}));

import { IMPORT_MAX_BYTES } from '@aperio/shared';

import { toBase64, useFileImport } from './useFileImport';

beforeEach(() => {
  vi.clearAllMocks();
  h.openDialog.mockResolvedValue('C:/Downloads/export.ics');
  Object.assign(h, { answer: null, fails: null });
});

const hook = () => renderHook(() => useFileImport()).result.current;
const files = () =>
  invokeMock.mock.calls.flatMap(([name, taken]) =>
    name === 'open_calendar_file' ? [(taken as { file: unknown }).file] : [],
  );

describe('useFileImport', () => {
  it('offers the files the plugins read, and opens the editor on one appointment', async () => {
    const chor = inFile('Chorprobe');
    h.answer = opened([chor], 'Eine Aufgabe bleibt draußen.');
    await hook().importFromDisk();
    expect(h.openDialog.mock.calls[0][0].filters).toEqual([
      { name: expect.any(String), extensions: ['ics', 'ical'] },
      { name: 'iCalendar-Datei (.ics)', extensions: ['ics', 'ical'] },
    ]);
    expect(files()).toEqual([{ from: { path: 'C:/Downloads/export.ics' } }]);
    expect(h.openEventEditor).toHaveBeenCalledWith(
      { opens: 'file', item: chor.event },
      { importNote: 'Eine Aufgabe bleibt draußen.' },
    );
    expect(h.openFileImport).not.toHaveBeenCalled();
    // Nothing to say is no note.
    h.answer = { ...opened([chor], ''), said: [] };
    await hook().importFromDisk();
    expect(h.openEventEditor.mock.lastCall?.[1].importNote).toBeNull();
  });

  it('lists several, and says what a file without one held', async () => {
    const two = [inFile('Chorprobe'), inFile('Yoga')];
    h.answer = opened(two, 'Zwei Termine.');
    await hook().importFromDisk();
    const several = { events: two, said: 'Zwei Termine.', inVain: false };
    expect(h.openFileImport).toHaveBeenLastCalledWith(several);
    h.answer = opened([], 'Kein Termin.', true);
    await hook().importFromDisk();
    const none = { events: [], said: 'Kein Termin.', inVain: true };
    expect(h.openFileImport).toHaveBeenLastCalledWith(none);
    expect(h.openEventEditor).not.toHaveBeenCalled();
  });

  it('says why nothing came of it', async () => {
    h.fails = { code: 'internal', message: 'locked' };
    await hook().importFromDisk();
    h.openDialog.mockRejectedValue(new Error('no picker'));
    await hook().importFromDisk();
    const said = h.openFileImport.mock.calls.map(([file]) => file);
    expect(said).toEqual([
      { events: [], said: expect.stringMatching(/locked/), inVain: true },
      { events: [], said: expect.stringMatching(/no picker/), inVain: true },
    ]);
  });

  it('does nothing when the open dialog is cancelled', async () => {
    h.openDialog.mockResolvedValue(null);
    await hook().importFromDisk();
    expect(files()).toEqual([]);
    expect(h.openFileImport).not.toHaveBeenCalled();
  });

  it('reads a dropped file from its bytes', async () => {
    h.answer = opened([inFile('Chorprobe')], '');
    await hook().importDropped(new File(['BEGIN:VCALENDAR'], 'export.ics'));
    expect(files()).toEqual([{ name: 'export.ics', from: { content: btoa('BEGIN:VCALENDAR') } }]);
    expect(h.openEventEditor).toHaveBeenCalledTimes(1);
  });

  it('names a dropped file it cannot read', async () => {
    const reads = vi.spyOn(FileReader.prototype, 'readAsArrayBuffer');
    reads.mockImplementation(function (this: FileReader) {
      Object.defineProperty(this, 'error', { value: new Error('gone') });
      this.onerror?.({} as ProgressEvent<FileReader>);
    });
    await hook().importDropped(new File(['BEGIN:VCALENDAR'], 'export.ics'));
    reads.mockRestore();
    const said = '„export.ics“ ließ sich nicht importieren: gone';
    expect(h.openFileImport).toHaveBeenCalledWith({ events: [], said, inVain: true });
  });

  it('hands the host at most one byte past what an import reads', async () => {
    h.answer = opened([], 'Zu groß.', true);
    await hook().importDropped(new File([new Uint8Array(IMPORT_MAX_BYTES + 4096)], 'film.ics'));
    const [{ from }] = files() as { from: { content: string } }[];
    expect(atob(from.content).length).toBe(IMPORT_MAX_BYTES + 1);
  });

  it('knows the host’s limit', () => {
    const host = readFileSync('../crates/host-core/src/file_import.rs', 'utf8');
    const limit = /pub const MAX_IMPORT_BYTES: u64 = (\d+) \* (\d+) \* (\d+);/.exec(host);
    const [a, b, c] = (limit ?? []).slice(1).map(Number);
    expect(a * b * c).toBe(IMPORT_MAX_BYTES);
  });
});

describe('toBase64', () => {
  it('encodes more bytes than one call may take', () => {
    const bytes = new Uint8Array(100_000).map((_, i) => i % 256);
    const decoded = Uint8Array.from(atob(toBase64(bytes)), (c) => c.charCodeAt(0));
    expect(decoded).toEqual(bytes);
  });
});
