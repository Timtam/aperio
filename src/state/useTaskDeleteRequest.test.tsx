import { act, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Task } from '../api/types';

/**
 * A future turn of a recurring task has nothing of its own to delete: the
 * Delete key says so and asks nothing (Toni, 2026-12-16).
 */

const h = vi.hoisted(() => ({
  announce: vi.fn(),
  invoke: vi.fn(() => Promise.resolve()),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('./calendarStoreContext', () => ({ useCalendarStore: () => ({ taskLists: [] }) }));
vi.mock('./dialogStateContext', () => ({ useDialogState: () => ({ invalidateData: () => {} }) }));

afterEach(() => {
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

describe('useTaskDeleteRequest', () => {
  it('says a projected turn cannot be deleted, and asks nothing', async () => {
    const { useTaskDeleteRequest } = await import('./useTaskDeleteRequest');
    let request: ((task: Task) => void) | undefined;
    function Probe() {
      const { requestTaskDelete, taskDeleteDialog } = useTaskDeleteRequest();
      request = requestTaskDelete;
      return <>{taskDeleteDialog}</>;
    }
    render(<Probe />);
    act(() => request!({ id: 't-1 occ 2026-12-23', list_id: 'L1', title: 'Gießen' } as Task));
    expect(h.announce).toHaveBeenCalledWith(
      'Das ist eine künftige Wiederholung von „Gießen“. Löschen kannst du die Aufgabe an ihrem aktuellen Tag oder in ihrem Editor; es wurde nichts gelöscht.',
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(h.invoke).not.toHaveBeenCalled();
  });
});
