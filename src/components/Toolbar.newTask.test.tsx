import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { ViewId, WeekStart } from '../state/viewMath';

/**
 * The toolbar's "New task" plans the task on the day the calendar has
 * selected (Toni, 2026-12-16), as Alt+N does; where nothing names a day —
 * the tasks view here — it starts in the backlog.
 */

const h = vi.hoisted(() => ({
  viewState: {
    view: 'day' as ViewId,
    setView: () => {},
    anchor: new Date(2026, 11, 16),
    jumpToToday: () => {},
    goPrev: () => {},
    goNext: () => {},
    weekStartsOn: 1 as WeekStart,
    weekNumbers: true,
  },
  dialogState: {
    openQuickAdd: vi.fn(),
    openQuickAddTask: vi.fn(),
    openSearch: () => {},
    openReminders: () => {},
  },
}));

vi.mock('../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => h.dialogState }));
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ dayViewMode: 'grid', setDayViewMode: () => {} }),
}));
vi.mock('../state/useFileImport', () => ({ useFileImport: () => ({ importFromDisk: () => {} }) }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('./CacheRefreshIndicator', () => ({ CacheRefreshIndicator: () => null }));
vi.mock('./SyncStatusIndicator', () => ({ SyncStatusIndicator: () => null }));

afterEach(() => {
  document.body.innerHTML = '';
  vi.clearAllMocks();
  h.viewState.view = 'day';
});

async function clickNewTask() {
  const { Toolbar } = await import('./Toolbar');
  render(<Toolbar />);
  fireEvent.click(screen.getByRole('button', { name: 'Neue Aufgabe' }));
}

describe("the toolbar's New task", () => {
  it('plans the task on the selected day in a calendar view', async () => {
    await clickNewTask();
    expect(h.dialogState.openQuickAddTask).toHaveBeenCalledWith({ defaultDate: '2026-12-16' });
  });

  it('starts it in the backlog from the tasks view', async () => {
    h.viewState.view = 'tasks';
    await clickNewTask();
    expect(h.dialogState.openQuickAddTask).toHaveBeenCalledWith({ defaultDate: undefined });
  });
});
