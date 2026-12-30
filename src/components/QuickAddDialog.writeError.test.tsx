import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import { localTimeZone, type Outcome } from '@aperio/shared';

import type { Calendar } from '../api/types';
import { stored } from '@aperio/shared/testing/settingsHost';
import { words } from '@aperio/shared/testing/removals';

/**
 * What the quick-add does with what the host says of the new appointment
 * (decision 273; `host_core::event_actions`): it stays open where nothing
 * stands, and shows one that stands in part with only Close, as saving again
 * would create it twice.
 */

const { invokeMock, host, invalidateData, announce } = vi.hoisted(() => ({
  invokeMock: vi.fn<[string, unknown?], Promise<unknown>>(),
  host: { answer: null as Promise<unknown> | null },
  invalidateData: vi.fn(),
  announce: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const STORE = {
  calendars: [{ id: 'cal-work', name: 'Arbeit', read_only: false }] as unknown as Calendar[],
  selectedCalendarIds: new Set(['cal-work']),
};
const VIEW_STATE = {
  anchor: new Date('2026-06-20T08:00:00'),
};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openEventEditor: async () => null, invalidateData }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

const answers = (text: string, stands: Outcome['stands']) =>
  Promise.resolve<Outcome>({ said: words(text), stands });
/** What was asked of the host to create. */
const created = () => invokeMock.mock.calls.filter(([name]) => name === 'add_event');

beforeEach(() => {
  host.answer = answers('Zahnarzt hinzugefügt.', 'whole');
  invokeMock.mockImplementation((name) =>
    name === 'add_event' ? host.answer! : Promise.resolve(null),
  );
});
afterEach(() => {
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

async function createAppointment(onClose = () => {}) {
  const { QuickAddDialog } = await import('./QuickAddDialog');
  render(<QuickAddDialog isOpen onClose={onClose} />);
  fireEvent.change(screen.getByRole('combobox', { name: /titel/i }), {
    target: { value: 'Zahnarzt' },
  });
  fireEvent.click(screen.getByRole('button', { name: /^anlegen$/i }));
}

describe('QuickAddDialog → creating an appointment', () => {
  it('asks for what was typed, says it stands, and closes', async () => {
    const onClose = vi.fn();
    await createAppointment(onClose);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(created()).toEqual([
      [
        'add_event',
        {
          event: {
            calendar_id: 'cal-work',
            title: 'Zahnarzt',
            day: '2026-06-20',
            time: expect.stringMatching(/^\d\d:\d\d$/),
            device: localTimeZone(),
          },
        },
      ],
    ]);
    expect(announce).toHaveBeenCalledWith('Zahnarzt hinzugefügt.');
    expect(stored.lastUsed).toEqual({ calendars: 'cal-work' });
  });

  it('is asked for once, however often Enter is pressed', async () => {
    let land = (_: Outcome) => {};
    host.answer = new Promise<Outcome>((resolve) => {
      land = resolve;
    });
    await createAppointment();
    const form = screen.getByRole('combobox', { name: /titel/i }).closest('form')!;
    await waitFor(() => expect(created()).toHaveLength(1));
    fireEvent.submit(form);
    await act(async () => land(await answers('Zahnarzt hinzugefügt.', 'whole')));
    expect(created()).toHaveLength(1);
  });

  it('stays open where nothing stands, and says why', async () => {
    host.answer = answers('Der Anbieter ist gerade ausgelastet.', 'nothing');
    const onClose = vi.fn();
    await createAppointment(onClose);
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Der Anbieter ist gerade ausgelastet.',
    );
    expect(onClose).not.toHaveBeenCalled();
    expect(stored.lastUsed).toEqual({});
  });

  it('only closes once the appointment stands without one of its steps', async () => {
    host.answer = answers('Der Termin wurde nur zum Teil gespeichert.', 'partly');
    const onClose = vi.fn();
    await createAppointment(onClose);
    const note = await screen.findByText(/nur zum Teil gespeichert/);
    await waitFor(() => expect(document.activeElement).toBe(note));
    expect(screen.queryByRole('button', { name: /^anlegen$/i })).toBeNull();
    expect(invalidateData).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /^schließen$/i }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
