import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import '../api/host';
import type { Calendar, CalendarEvent } from '../api/types';
import { LOSES, asksFirst, brought, broughtBy } from '@aperio/shared/testing/bringing';
import { anEvent } from '@aperio/shared/testing/items';
import { MoveCopyDialog } from './MoveCopyDialog';

/**
 * An event moved or copied from its dialog: the core asks, writes and says what became of
 * it.
 */

const invokeMock = vi.hoisted(() => vi.fn<[string, unknown?], Promise<unknown>>());
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const h = vi.hoisted(() => ({
  announced: [] as string[],
  store: {} as Record<string, unknown>,
}));
const invalidateData = vi.hoisted(() => vi.fn());
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => ({ invalidateData }) }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (said: string) => h.announced.push(said),
}));

/** "Privat", where the events are, and "Arbeit". */
const calendars = (areReadOnly: { home?: boolean; work?: boolean } = {}) => {
  const home = { id: 'cal-home', name: 'Privat', read_only: areReadOnly.home === true };
  const work = { id: 'cal-work', name: 'Arbeit', read_only: areReadOnly.work === true };
  h.store = {
    calendars: [home, work] as unknown as Calendar[],
    taskLists: [],
    selectedCalendarIds: new Set(['cal-home', 'cal-work']),
    selectedTaskListIds: new Set<string>(),
  };
};

const EVENT = anEvent({ id: 'ev-1', calendar_id: 'cal-home', title: 'Zahnarzt' });
const DATE = {
  ...anEvent({
    id: 'ev-1@2026-12-14T09:00:00.000Z',
    calendar_id: 'cal-home',
    title: 'Teamrunde',
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  }),
  series_id: 'ev-1',
  occurrence_start: '2026-12-14T09:00:00.000Z',
};

const onClose = vi.fn();
function open(mode: 'move' | 'copy' = 'move', event: CalendarEvent = EVENT) {
  // Stands before the dialog does, as in the app.
  const root = document.body.appendChild(document.createElement('div'));
  root.id = 'app-root';
  const target = { kind: 'event', event, defaultMode: mode } as const;
  render(<MoveCopyDialog isOpen onClose={onClose} target={target} />, { container: root });
}
const press = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
async function intoWork(submit: 'Verschieben' | 'Kopieren') {
  fireEvent.change(await screen.findByRole('combobox'), { target: { value: 'cal-work' } });
  press(submit);
}
/** The host answers `answer`. */
const answering = (answer: (payload: unknown) => unknown) =>
  invokeMock.mockImplementation(async (command, payload) =>
    command === 'bring_event' ? answer(payload) : [],
  );
/** The host answers when it is told to. */
function answeringLater() {
  let arrive: (answer: unknown) => void = () => {};
  invokeMock.mockImplementation((command) =>
    command === 'bring_event' ? new Promise((resolve) => (arrive = resolve)) : Promise.resolve([]),
  );
  return (answer: unknown) => act(async () => arrive(answer));
}
const written = () => broughtBy(invokeMock.mock.calls);
const question = () => screen.findByRole('dialog', { name: 'Trotzdem?' });

calendars();
afterEach(() => {
  document.body.innerHTML = '';
  calendars();
  invokeMock.mockReset();
  invalidateData.mockClear();
  onClose.mockClear();
  h.announced.length = 0;
});

describe('MoveCopyDialog → from a calendar Aperio cannot write to', () => {
  it('offers copying only and says why, into a calendar that takes it', async () => {
    calendars({ home: true });
    answering(() => brought('Kopiert.'));
    open('move');
    await screen.findByText(
      'Aus diesem Kalender lässt sich nur kopieren: Aperio kann ihn nicht bearbeiten.',
    );
    expect(screen.queryByRole('radio', { name: 'Verschieben' })).toBeNull();
    expect(screen.queryByRole('option', { name: /Privat/ })).toBeNull();
    // The defaults, as they stand: a copy, into "Arbeit".
    press('Kopieren');
    await waitFor(() => expect(h.announced).toEqual(['Kopiert.']));
    expect(written()).toMatchObject([{ way: 'copy', into: 'cal-work' }]);
  });

  it('says so when no calendar takes the copy, and writes nothing', async () => {
    calendars({ home: true, work: true });
    open('copy');
    const sentence = 'Es gibt keinen Kalender, in den Aperio diesen Termin kopieren kann.';
    await screen.findByText(sentence);
    expect(screen.queryByRole('combobox')).toBeNull();
    press('Kopieren');
    await waitFor(() => expect(screen.getAllByText(sentence)).toHaveLength(2));
    expect(written()).toEqual([]);
  });
});

describe('MoveCopyDialog → an event', () => {
  it('is asked about first, on the safe answer, and goes nowhere on Abbrechen', async () => {
    answering(asksFirst(LOSES, brought('Verschoben.')));
    open();
    await intoWork('Verschieben');
    const cancel = within(await question()).getByRole('button', { name: 'Abbrechen' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    fireEvent.click(cancel);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Trotzdem?' })).toBeNull());
    expect(written()).toEqual([]);
    // The dialog is still there to choose another calendar.
    expect(screen.getByRole('button', { name: 'Verschieben' })).toBeEnabled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('goes to the calendar that was picked once the answer is yes', async () => {
    answering(asksFirst(LOSES, brought('Verschoben.')));
    open();
    await intoWork('Verschieben');
    fireEvent.click(within(await question()).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(written()).toMatchObject([
      { event_id: 'ev-1', calendar_id: 'cal-home', way: 'move', into: 'cal-work' },
    ]);
    expect(h.announced).toEqual(['Verschoben.']);
  });

  it('goes as the whole series, or as the one date', async () => {
    answering(() => brought('Kopiert.'));
    for (const [scope, only_this, occurrence] of [
      ['Gesamte Serie', false, null],
      ['Nur diesen Termin', true, '2026-12-14T09:00:00.000Z'],
    ] as const) {
      invokeMock.mockClear();
      open('copy', DATE);
      fireEvent.click(await screen.findByRole('radio', { name: scope }));
      await intoWork('Kopieren');
      await waitFor(() => expect(written()).toHaveLength(1));
      expect(written()[0]).toMatchObject({ event_id: 'ev-1', only_this, occurrence });
      document.body.innerHTML = '';
    }
  });

  it('waits in its dialog while it is written in steps, and is written once', async () => {
    const arrive = answeringLater();
    open();
    await intoWork('Verschieben');
    await arrive({ step: 'ready', in_steps: true });
    await screen.findByRole('dialog', { name: /^Vorgang läuft/ });
    fireEvent.click(screen.getByText('Verschieben', { selector: 'button' }));
    await arrive(brought('Verschoben.'));
    await waitFor(() => expect(h.announced).toEqual(['Verschoben.']));
    expect(screen.queryByRole('dialog', { name: /^Vorgang läuft/ })).toBeNull();
    expect(written().filter((_, i) => i > 0)).toHaveLength(1);
  });

  it('is not closed until it is through: Escape and Abbrechen wait', async () => {
    const arrive = answeringLater();
    open();
    await intoWork('Verschieben');
    fireEvent.keyDown(screen.getByRole('combobox'), { key: 'Escape' });
    press('Abbrechen');
    expect(onClose).not.toHaveBeenCalled();
    await arrive(brought('Verschoben.'));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('leaves the dialog open to try again where nothing of it stands', async () => {
    answering(() => brought('Das ging nicht.', { stands: 'nothing' }));
    open();
    await intoWork('Verschieben');
    expect((await screen.findByRole('alert')).textContent).toBe('Das ging nicht.');
    expect(screen.getByRole('button', { name: 'Verschieben' })).toBeEnabled();
  });

  it('can only be closed where part of it stands, which has the focus (210)', async () => {
    answering(() => brought('Das Original blieb.', { stands: 'partly' }));
    open();
    await intoWork('Verschieben');
    const said = await screen.findByText('Das Original blieb.');
    await waitFor(() => expect(document.activeElement).toBe(said));
    // Moving it again would make a second one.
    expect(screen.queryByRole('button', { name: 'Verschieben' })).toBeNull();
    expect(invalidateData).toHaveBeenCalled();
    press('Schließen');
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
