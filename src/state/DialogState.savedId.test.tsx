import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import { noteSavedEvent } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';

/**
 * A group dialog waits under the editor it opened. When the save hands the
 * event back under a new id (Exchange folds its ChangeKey into the id), the
 * waiting frame follows: before, the dialog looked its event up by the old id
 * and said it was in no group (Toni's manual round, 2026-11-28).
 */
const { invokeMock, store } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  store: { calendars: [{ id: 'cal-ews', name: 'Exchange' }] },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('./calendarStoreContext', () => ({ useCalendarStore: () => store }));

import { DialogStateProvider } from './DialogState';
import { useDialogState } from './dialogStateContext';

const exchangeSeries = {
  id: 'ews:A|ck1',
  calendar_id: 'cal-ews',
  title: '107b Neu',
  start: '2026-11-04T00:00:00Z',
  end: '2026-11-04T01:00:00Z',
  recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
} as unknown as CalendarEvent;

const unrelated = {
  ...exchangeSeries,
  id: 'ews:B|ck1',
  recurrence: null,
} as unknown as CalendarEvent;

function Probe() {
  const d = useDialogState();
  const m = d.mode;
  return (
    <div>
      <span data-testid="kind">{m.kind}</span>
      <span data-testid="group-event">{m.kind === 'eventGroup' ? m.event.id : ''}</span>
      <button type="button" onClick={() => d.openEventGroup(exchangeSeries)}>
        open-group
      </button>
      <button type="button" onClick={() => d.openEventDialog(unrelated)}>
        open-editor
      </button>
      <button type="button" onClick={() => d.close()}>
        close
      </button>
    </div>
  );
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
});

describe('DialogState → a group dialog follows a save that minted a new id', () => {
  it('rewrites the waiting group frame, so it opens on the new id', async () => {
    render(
      <DialogStateProvider>
        <Probe />
      </DialogStateProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'open-group' }));
    expect(screen.getByTestId('group-event').textContent).toBe('ews:A|ck1');
    fireEvent.click(screen.getByRole('button', { name: 'open-editor' }));
    expect(screen.getByTestId('kind').textContent).toBe('event');

    act(() => {
      noteSavedEvent(exchangeSeries, { ...exchangeSeries, id: 'ews:A|ck2' });
    });
    fireEvent.click(screen.getByRole('button', { name: 'close' }));
    expect(screen.getByTestId('kind').textContent).toBe('eventGroup');
    expect(screen.getByTestId('group-event').textContent).toBe('ews:A|ck2');
  });

  it('leaves a group frame of another event alone', () => {
    render(
      <DialogStateProvider>
        <Probe />
      </DialogStateProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'open-group' }));
    act(() => {
      noteSavedEvent(unrelated, { ...unrelated, id: 'ews:B|ck2' });
    });
    expect(screen.getByTestId('group-event').textContent).toBe('ews:A|ck1');
  });
});
