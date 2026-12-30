import { fireEvent, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { ViewId } from '../state/viewMath';

/**
 * Alt+N and Alt+Shift+N plan the new task on the day the calendar has
 * selected (Toni, 2026-12-16), as Enter on an empty day does; where nothing
 * names a day — the tasks view, the backlog rail — the task starts in the
 * backlog, as before.
 */

const h = vi.hoisted(() => ({
  viewState: { view: 'week' as ViewId, anchor: new Date(2026, 11, 16) },
  dialogState: {
    mode: { kind: 'none' },
    openEventEditor: vi.fn(),
    openTaskDialog: vi.fn(),
    openQuickAdd: vi.fn(),
    openQuickAddTask: vi.fn(),
    openSearch: vi.fn(),
    openReminders: vi.fn(),
    openSettings: vi.fn(),
  },
}));

vi.mock('../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => h.dialogState }));
vi.mock('../state/useFileImport', () => ({ useFileImport: () => ({ importFromDisk: () => {} }) }));

afterEach(() => {
  vi.clearAllMocks();
  h.viewState.view = 'week';
});

async function press(key: string, shiftKey = false) {
  const { useDialogShortcuts } = await import('./useDialogShortcuts');
  const hook = renderHook(() => useDialogShortcuts());
  fireEvent.keyDown(window, { key, altKey: true, shiftKey });
  hook.unmount();
}

describe('a new task from the keyboard', () => {
  it('is planned on the selected day from a calendar view (Alt+N)', async () => {
    await press('n');
    expect(h.dialogState.openQuickAddTask).toHaveBeenCalledWith({ defaultDate: '2026-12-16' });
  });

  it('opens the full editor on the selected day (Alt+Shift+N)', async () => {
    await press('N', true);
    expect(h.dialogState.openTaskDialog).toHaveBeenCalledWith(null, { defaultDate: '2026-12-16' });
  });

  it('starts in the backlog from the backlog rail beside the week (review round 1 of #310)', async () => {
    document.body.innerHTML = '<div data-region="backlog"><ul tabindex="0"></ul></div>';
    document.querySelector<HTMLElement>('ul')!.focus();
    await press('n');
    expect(h.dialogState.openQuickAddTask).toHaveBeenCalledWith({ defaultDate: undefined });
    document.body.innerHTML = '';
  });

  it('starts in the backlog from the tasks view', async () => {
    h.viewState.view = 'tasks';
    await press('n');
    expect(h.dialogState.openQuickAddTask).toHaveBeenCalledWith({ defaultDate: undefined });
    await press('N', true);
    expect(h.dialogState.openTaskDialog).toHaveBeenCalledWith(null, { defaultDate: undefined });
  });
});

it('opens the full editor of an event on the selected day (Ctrl+Shift+N)', async () => {
  const { useDialogShortcuts } = await import('./useDialogShortcuts');
  const hook = renderHook(() => useDialogShortcuts());
  fireEvent.keyDown(window, { key: 'N', ctrlKey: true, shiftKey: true });
  hook.unmount();
  const open = { opens: 'new', day: '2026-12-16' };
  expect(h.dialogState.openEventEditor).toHaveBeenCalledWith(open);
});
