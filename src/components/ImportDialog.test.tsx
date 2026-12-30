import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { importList, type FileIntoCalendar, type ImportList, type OpenedFile } from '@aperio/shared';

import type { Calendar } from '../api/types';
import {
  cameIn,
  goes,
  HELD,
  IMPORT_LOSES,
  inFile,
  looked,
  REFUSED,
} from '@aperio/shared/testing/fileImport';
import { asksFirst } from '@aperio/shared/testing/taskActions';

/**
 * The import dialog (DESIGN-file-import.md): a file of several appointments
 * as a list, each to open in the editor or all chosen ones to import together;
 * a file with nothing to import, or one that failed, as a sentence. What a
 * calendar makes of them, and what is asked and said, is the core's.
 */

const h = vi.hoisted(() => ({
  answers: {} as Record<string, (taken: never) => unknown>,
  store: {} as { calendars: unknown[]; selectedCalendarIds: ReadonlySet<string> },
  openEventEditor: vi.fn(),
  invalidateData: vi.fn(),
  announce: vi.fn(),
}));
const invokeMock = vi.hoisted(() =>
  vi.fn(async (name: string, taken?: unknown) => h.answers[name]?.(taken as never) ?? null),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openEventEditor: h.openEventEditor,
    invalidateData: h.invalidateData,
  }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));

import { ImportDialog } from './ImportDialog';

const calendar = (id: string, name: string, read_only = false) =>
  ({ id, name, read_only, account_id: 'local' }) as unknown as Calendar;

/** What each calendar makes of them; „Privat“ takes them all. */
let becomes: Record<string, () => FileIntoCalendar | Promise<FileIntoCalendar>>;

beforeEach(() => {
  document.body.innerHTML = '';
  vi.clearAllMocks();
  h.store = {
    calendars: [calendar('home', 'Privat'), calendar('work', 'Arbeit')],
    selectedCalendarIds: new Set(['home', 'work']),
  };
  becomes = {};
  h.answers = {
    look_into_calendar: ({ calendar_id, events }: { calendar_id: string; events: unknown[] }) =>
      becomes[calendar_id]?.() ?? looked(events.map(() => goes())),
  };
});

const FILE: OpenedFile = {
  events: [inFile('Chorprobe'), inFile('Yoga')],
  said: 'In „export.ics“ stehen 2 Termine.',
  inVain: false,
};
const EMPTY: OpenedFile = { events: [], said: 'In „leer.ics“ steht kein Termin.', inVain: true };

/** Until what the calendar answered shows. */
const settled = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

async function open(file = FILE, list: ImportList = importList(file.events.map((it) => it.event))) {
  const onClose = vi.fn();
  render(<ImportDialog isOpen onClose={onClose} file={file} list={list} />);
  await settled();
  return { list, onClose };
}

const box = (name: string | RegExp) => screen.getByRole<HTMLInputElement>('checkbox', { name });
const into = () => screen.getByLabelText<HTMLSelectElement>('In Kalender');
const importButton = () => screen.getByRole('button', { name: /importieren$/ });
const press = async (button: HTMLElement) => {
  await act(async () => void fireEvent.click(button));
  await settled();
};
const choose = async (value: string) => {
  fireEvent.change(into(), { target: { value } });
  await settled();
};
const imports = () => invokeMock.mock.calls.filter(([name]) => name === 'import_events');
const announced = () => h.announce.mock.calls.map(([said]) => said as string);

describe('ImportDialog → several appointments', () => {
  it('says what the file holds first, and offers each', async () => {
    await open();
    expect(screen.getByText(FILE.said)).toBeTruthy();
    expect(screen.getAllByRole('checkbox')).toHaveLength(2);
    expect(box('Chorprobe').checked).toBe(true);
    expect(importButton().textContent).toBe('2 Termine importieren');
  });

  it('imports the chosen ones into the calendar chosen, says so and closes', async () => {
    h.answers.import_events = () => cameIn('Importiert in Arbeit.', ['whole']);
    const { onClose } = await open();
    await choose('work');
    fireEvent.click(box('Yoga'));
    await press(importButton());
    expect(imports()).toEqual([
      ['import_events', { events: expect.objectContaining({ calendar_id: 'work' }), said: expect.anything() }],
    ]);
    const [, taken] = imports()[0] as [string, { events: { events: unknown[] } }];
    expect(taken.events.events).toEqual([
      { event: FILE.events[0].event, into: 'new', held: 'no' },
    ]);
    expect(announced()).toEqual(['Importiert in Arbeit.']);
    expect(h.invalidateData).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('stays open where not all arrived, says why and marks those that did', async () => {
    h.answers.import_events = () => cameIn('Yoga kam nicht an.', ['whole', 'not'], 'partly');
    const { onClose } = await open();
    await press(importButton());
    expect(document.activeElement?.textContent).toBe('Yoga kam nicht an.');
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getAllByRole('checkbox')).toEqual([box('Yoga')]);
    // A stop of its own, so that the reader reaches it in the dialog.
    expect(screen.getByText(/^Chorprobe, importiert/).tabIndex).toBe(0);
    // The same sentence once more is read once more.
    const first = document.activeElement;
    h.answers.import_events = () => cameIn('Yoga kam nicht an.', ['not'], 'nothing');
    await press(importButton());
    expect(document.activeElement?.textContent).toBe('Yoga kam nicht an.');
    expect(document.activeElement).not.toBe(first);
  });

  it('asks first, and imports nothing after a no', async () => {
    h.answers.import_events = asksFirst(IMPORT_LOSES, cameIn('Da.', ['whole', 'whole']));
    const { onClose } = await open();
    await press(importButton());
    const question = screen.getByRole('dialog', { name: 'Termine importieren?' });
    await press(within(question).getByRole('button', { name: 'Abbrechen' }));
    expect(onClose).not.toHaveBeenCalled();
    expect(imports()).toHaveLength(1);
    await press(importButton());
    const again = screen.getByRole('dialog', { name: 'Termine importieren?' });
    await press(within(again).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(announced()).toEqual(['Da.']);
  });

  it('holds everything while it writes', async () => {
    let finish = () => {};
    h.answers.import_events = () =>
      new Promise((resolve) => {
        finish = () => resolve(cameIn('Da.', ['whole', 'whole']));
      });
    const { onClose } = await open();
    await press(importButton());
    fireEvent.click(box('Yoga'));
    fireEvent.change(into(), { target: { value: 'work' } });
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    fireEvent.click(screen.getByRole('button', { name: /Yoga/ }));
    await press(importButton());
    expect([box('Yoga').checked, into().value]).toEqual([true, 'home']);
    expect(onClose).not.toHaveBeenCalled();
    expect(h.openEventEditor).not.toHaveBeenCalled();
    expect(imports()).toHaveLength(1);
    await act(async () => finish());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('opens one in the editor and marks it once it arrived, also behind another dialog', async () => {
    const { list } = await open();
    fireEvent.click(box('Chorprobe'));
    fireEvent.click(screen.getByRole('button', { name: /Yoga/ }));
    const [toOpen, options] = h.openEventEditor.mock.calls[0];
    expect(toOpen).toEqual({ opens: 'file', item: FILE.events[1].event, calendar_id: 'home' });
    // The editor takes the place of the dialog, which comes back with what it held.
    cleanup();
    options.onImported('whole');
    await open(FILE, list);
    expect(screen.getByText(/^Yoga, importiert/)).toBeTruthy();
    expect(box('Chorprobe').checked).toBe(false);
    expect(importButton()).toHaveAttribute('aria-disabled', 'true');
  });
});

describe('ImportDialog → what a calendar makes of them', () => {
  it('says so once, and shows it beside the calendar and at each', async () => {
    becomes.home = () =>
      looked([goes(), HELD], { notes: ['Ohne Gäste.'], said: 'Einer steht schon dort.' });
    const { list } = await open();
    expect(announced()).toEqual(['Einer steht schon dort.']);
    expect(screen.getByText('Ohne Gäste.').tabIndex).toBe(0);
    const held = box('Yoga, steht schon dort');
    expect(held.checked).toBe(false);
    fireEvent.click(held);
    expect(box('Yoga, kommt als Kopie').checked).toBe(true);
    cleanup();
    await open(FILE, list);
    expect(announced()).toHaveLength(1);
    expect(box('Yoga, kommt als Kopie').checked).toBe(true);
  });

  it('says why one cannot go in when it is pressed', async () => {
    becomes.home = () => looked([goes(), REFUSED]);
    await open();
    const refused = box(/^Yoga/);
    expect(refused).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(refused);
    expect(refused.checked).toBe(false);
    expect(announced()).toEqual(['Der Kalender kann die Zeitzone nicht speichern.']);
  });

  it('imports nothing while it asks, and says so', async () => {
    becomes.home = () => new Promise(() => {});
    await open();
    expect(screen.getByText(/„Privat“/)).toBeTruthy();
    await press(importButton());
    expect(document.activeElement?.textContent).toMatch(/noch/);
    expect(imports()).toEqual([]);
  });

  it('keeps you on the note while the calendar answers', async () => {
    let answer = (_: FileIntoCalendar) => {};
    becomes.home = () => new Promise((resolve) => (answer = resolve));
    await open();
    screen.getByText(/Aperio prüft/).focus();
    await act(async () => answer(looked([goes(), goes()], { notes: ['Nichts davon steht dort.'] })));
    expect(document.activeElement?.textContent).toBe('Nichts davon steht dort.');
  });

  it('asks once more where that failed', async () => {
    becomes.home = () => Promise.reject({ code: 'internal', message: 'locked' });
    await open();
    expect(screen.getByText(/locked/)).toBeTruthy();
    delete becomes.home;
    await press(importButton());
    expect(document.activeElement?.textContent).toMatch(/locked/);
    h.answers.import_events = () => cameIn('Da.', ['whole', 'whole']);
    await press(importButton());
    expect(announced()).toEqual(['Da.']);
  });
});

describe('ImportDialog → its calendar', () => {
  it('waits for the calendars, and leaves one that went', async () => {
    const { calendars } = h.store;
    h.store = { ...h.store, calendars: [] };
    const list = importList(FILE.events.map((it) => it.event));
    const dialog = <ImportDialog isOpen onClose={() => {}} file={FILE} list={list} />;
    const { rerender } = render(dialog);
    await press(importButton());
    expect(document.activeElement?.textContent).toBe(
      'Es gibt keinen Kalender, in den Aperio Termine schreiben kann.',
    );
    h.store = { ...h.store, calendars };
    rerender(<ImportDialog isOpen onClose={() => {}} file={FILE} list={list} />);
    await settled();
    expect(into().value).toBe('home');
    h.store = { ...h.store, calendars: calendars.slice(1) };
    rerender(<ImportDialog isOpen onClose={() => {}} file={FILE} list={list} />);
    await settled();
    expect(into().value).toBe('work');
  });
});

describe('ImportDialog → nothing to import', () => {
  it('says what there is to say of the file, as the first stop', async () => {
    await open(EMPTY);
    const said = screen.getByText(EMPTY.said);
    expect(said.tabIndex).toBe(0);
    expect(said.className).toContain('warning');
    expect(screen.queryByRole('checkbox')).toBeNull();
    cleanup();
    await open({ ...EMPTY, said: 'Zusage eingetragen.', inVain: false });
    expect(screen.getByText('Zusage eingetragen.').className).not.toContain('warning');
  });
});
