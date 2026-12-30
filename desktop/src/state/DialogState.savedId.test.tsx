import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import { noteSavedEvent } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { anEditor, opensAs } from '@aperio/shared/testing/eventForm';
import { anEvent } from '@aperio/shared/testing/items';

/**
 * A group dialog waits under the editor it opened. When the save hands the
 * event back under a new id (Exchange folds its ChangeKey into the id), the
 * waiting frame follows: before, the dialog looked its event up by the old id
 * and said it was in no group (Toni's manual round, 2026-11-28).
 */
const h = vi.hoisted(() => ({ opens: null as unknown }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (command: string) => (command === 'open_event' ? h.opens : null),
}));

import { DialogStateProvider } from './DialogState';
import { useDialogState } from './dialogStateContext';

const exchangeSeries = anEvent({
  id: 'ews:A|ck1',
  recurrence: { rrule: 'FREQ=DAILY', exceptions: [] } as CalendarEvent['recurrence'],
});
const unrelated = anEvent({ id: 'ews:B|ck1' });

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
});

describe('DialogState → a group dialog follows a save that minted a new id', () => {
  it('rewrites the waiting group frame, so it opens on the new id', async () => {
    h.opens = opensAs(anEditor(unrelated));
    render(
      <DialogStateProvider>
        <Probe />
      </DialogStateProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'open-group' }));
    expect(screen.getByTestId('group-event').textContent).toBe('ews:A|ck1');
    fireEvent.click(screen.getByRole('button', { name: 'open-editor' }));
    await waitFor(() => expect(screen.getByTestId('kind').textContent).toBe('event'));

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
