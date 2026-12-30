import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Task } from '../api/types';
import { refused } from '@aperio/shared/testing/removals';

/**
 * A future turn of a recurring task has nothing of its own to delete: the
 * Delete key says so and asks nothing (Toni, 2026-12-16).
 */

const h = vi.hoisted(() => ({
  announce: vi.fn(),
  invoke: vi.fn<[string, unknown?], Promise<unknown>>(() => Promise.resolve()),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
const store = vi.hoisted(() => ({ taskLists: [] as { id: string; read_only: boolean }[] }));
vi.mock('./calendarStoreContext', () => ({ useCalendarStore: () => store }));
vi.mock('./dialogStateContext', () => ({ useDialogState: () => ({ invalidateData: () => {} }) }));

afterEach(() => {
  document.body.innerHTML = '';
  store.taskLists = [];
  vi.clearAllMocks();
});

async function requestFor(task: Task) {
  const { useTaskDeleteRequest } = await import('./useTaskDeleteRequest');
  let request: ((task: Task) => void) | undefined;
  function Probe() {
    const { requestTaskDelete, taskDeleteDialog } = useTaskDeleteRequest();
    request = requestTaskDelete;
    return <>{taskDeleteDialog}</>;
  }
  render(<Probe />);
  act(() => request!(task));
}

const TURN = { id: 't-1 occ 2026-12-23', list_id: 'L1', title: 'Gießen' } as Task;

describe('useTaskDeleteRequest', () => {
  it('says a projected turn cannot be deleted, and asks nothing', async () => {
    await requestFor(TURN);
    expect(h.announce).toHaveBeenCalledWith(
      '„Gießen“ ist hier nur ein künftiges Vorkommen. Die Aufgabe selbst löschst du in ihrem Editor (Eingabe) oder nach „Zur aktuellen Aufgabe“ im Kontextmenü. Es wurde nichts gelöscht.',
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(h.invoke).not.toHaveBeenCalled();
  });

  it('says first that a read-only list cannot be changed, which no other way gets round (review round 1 of #310)', async () => {
    store.taskLists = [{ id: 'L1', read_only: true }];
    h.invoke.mockResolvedValue(refused('Diese Liste ist nur zum Lesen.'));
    await requestFor(TURN);
    await waitFor(() =>
      expect(h.announce.mock.calls).toEqual([['Diese Liste ist nur zum Lesen.']]),
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
