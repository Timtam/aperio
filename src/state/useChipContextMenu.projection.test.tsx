import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';


import type { Calendar, Task } from '../api/types';

/**
 * The menu of a recurring task's preview (a read-only future occurrence):
 * Edit, and "Zur aktuellen Aufgabe", which hands the view the day of the real
 * row and says where it went — with the calendar week when the jump lands in
 * another one and week numbers are on (TODO B14, from #310: the selection
 * now sits on the task, whose name says no week, where the day cell it used
 * to land on said it).
 */

const { invokeMock, invalidateData, announced, menuPick } = vi.hoisted(() => {
  const announced: string[] = [];
  /** The entry the native menu answers with. */
  const menuPick: { current: string | null } = { current: null };
  const invokeMock = vi.fn((command: string, _args?: unknown) =>
    Promise.resolve(command === 'show_context_menu' ? menuPick.current : null),
  );
  return { invokeMock, invalidateData: vi.fn(), announced, menuPick };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openMoveCopy: () => {},
    openEventGroup: () => {},
    openPlanTask: () => {},
    invalidateData,
  }),
}));
const STORE = { colorLabels: [], calendars: [] as Calendar[] };
vi.mock('./calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('./useTaskStatusToggle', () => ({ useTaskStatusActions: () => ({ set: vi.fn() }) }));
vi.mock('./useTaskPriority', () => ({ useTaskPriorityAction: () => vi.fn() }));
vi.mock('./taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ priorityScale: 'two-level' }),
}));

import { useChipContextMenu } from './useChipContextMenu';
import { ViewStateContext, type ViewStateValue } from './viewStateContext';

const SERIES = {
  id: 't-1',
  list_id: 'L1',
  title: 'Bericht',
  status: 'open',
  priority: 'medium',
  parent_id: null,
  assignees: [],
  scheduled_date: '2026-11-04',
} as unknown as Task;

afterEach(() => {
  invokeMock.mockClear();
  announced.length = 0;
  menuPick.current = null;
});

/** The hook under a view standing on `anchor`, or under none. */
function menu(view?: { anchor: Date; weekNumbers: boolean }) {
  const wrapper = view
    ? ({ children }: { children: ReactNode }) => (
        <ViewStateContext.Provider
          value={{ ...view, weekStartsOn: 1 } as unknown as ViewStateValue}
        >
          {children}
        </ViewStateContext.Provider>
      )
    : undefined;
  return renderHook(() => useChipContextMenu(), { wrapper }).result;
}
const menuItems = () =>
  invokeMock.mock.calls
    .filter(([command]) => command === 'show_context_menu')
    .map(([, args]) =>
      (args as { request: { items: { id: string }[] } }).request.items.map((item) => item.id),
    );

describe('the menu of a recurring task preview', () => {
  it('offers the jump only where the real row has a day', async () => {
    const result = menu();
    await act(() => result.current.openForTaskProjection(SERIES, () => {}));
    await act(() =>
      result.current.openForTaskProjection(
        { ...SERIES, id: 't-1 occ 2026-11-11' } as Task,
        () => {},
      ),
    );
    expect(menuItems()).toEqual([['edit', 'goToCurrent'], ['edit']]);
  });

  it('moves the view first, then says the day', async () => {
    menuPick.current = 'goToCurrent';
    const order: string[] = [];
    const result = menu({ anchor: new Date(2026, 10, 6), weekNumbers: true });
    await act(() =>
      result.current.openForTaskProjection(SERIES, (day) => {
        order.push(`jump ${day.getFullYear()}-${day.getMonth() + 1}-${day.getDate()} ${day.getHours()}`);
        order.push(`said ${announced.length}`);
      }),
    );
    expect(order).toEqual(['jump 2026-11-4 0', 'said 0']);
    // The same week: the day alone.
    expect(announced).toEqual(['Zeigt jetzt Mittwoch, 4. November 2026']);
  });

  it('says the week when the jump lands in another one and week numbers are on', async () => {
    menuPick.current = 'goToCurrent';
    const result = menu({ anchor: new Date(2026, 10, 11), weekNumbers: true });
    await act(() => result.current.openForTaskProjection(SERIES, () => {}));
    expect(announced).toEqual(['Zeigt jetzt Mittwoch, 4. November 2026, Kalenderwoche 45']);
  });

  it('says the day alone without week numbers, or outside a calendar view', async () => {
    menuPick.current = 'goToCurrent';
    const off = menu({ anchor: new Date(2026, 10, 11), weekNumbers: false });
    await act(() => off.current.openForTaskProjection(SERIES, () => {}));
    const outside = menu();
    await act(() => outside.current.openForTaskProjection(SERIES, () => {}));
    expect(announced).toEqual([
      'Zeigt jetzt Mittwoch, 4. November 2026',
      'Zeigt jetzt Mittwoch, 4. November 2026',
    ]);
  });
});
