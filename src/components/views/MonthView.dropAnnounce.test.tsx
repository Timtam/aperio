import { act, fireEvent, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../../api/types';
import { OriginalKeptError } from '../../state/moveActions';
import type { WeekStart } from '../../state/viewMath';

/**
 * What the month view says after a drop on a day (DESIGN-event-time-zone.md,
 * 3.2: K1, K6). The move reports where the dragged row's start landed; where
 * that is another time of day on this device, the sentence names it, also
 * after the deleted occurrences that came back (253) and after an original
 * that stayed (277).
 */

const h = vi.hoisted(() => {
  const viewState = {
    anchor: new Date(2026, 4, 15),
    pageTurn: 0,
    weekStartsOn: 1 as WeekStart,
    weekNumbers: false,
    setAnchor: () => {},
    goPrev: () => {},
    goNext: () => {},
  };
  const store = {
    calendars: [],
    colorLabels: [],
    sectionColorById: new Map(),
    sectionsByList: {},
    loadSections: () => {},
    needSections: () => {},
    selectedCalendarIds: new Set<string>(),
  };
  const dialogState = {
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openCreateChooser: () => {},
    invalidateData: () => {},
    dataVersion: 0,
  };
  const events = { events: [] as unknown[], calendarById: new Map(), loading: false };
  const tasks = { tasks: [], taskListById: new Map() };
  const announce = vi.fn();
  const moveEventToSlot = vi.fn();
  return { viewState, store, dialogState, events, tasks, announce, moveEventToSlot };
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: () => Promise.resolve([]) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/moveActions', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../state/moveActions')>()),
  moveEventToSlot: h.moveEventToSlot,
}));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../../state/useEvents', () => ({ useEvents: () => h.events }));
vi.mock('../../state/useEventGroups', () => ({
  useEventGroups: (events: unknown[]) => ({ groups: [], events }),
}));
vi.mock('../../state/useTasks', () => ({ useTasks: () => h.tasks }));
vi.mock('../../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ visualEffortSizing: false, priorityScale: 'three' }),
}));
vi.mock('../../state/currentUser', () => ({ useCurrentUserByList: () => ({}) }));
vi.mock('../../state/useTaskListShowCompleted', () => ({
  useTaskListShowCompleted: () => ({ shouldShow: () => false }),
}));
vi.mock('../../state/useTaskStatusToggle', () => ({ useTaskStatusToggle: () => () => {} }));
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../../state/useChipContextMenu', () => ({
  useChipContextMenu: () => ({
    openForEvent: () => {},
    openForTask: () => {},
    openForTaskProjection: () => {},
  }),
}));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogState }));
vi.mock('../../state/useDayLogSummaries', () => ({
  useDayLogSummaries: () => ({ symbolsFor: () => '', spokenFor: () => '' }),
}));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../DayCheckInButton', () => ({ DayCheckInButton: () => null }));
vi.mock('../BacklogRail', () => ({ BacklogRail: () => null }));
vi.mock('../ExceptionsLossQuestion', () => ({
  useExceptionsLossQuestion: () => ({ ask: async () => true, dialog: null }),
}));

afterEach(() => {
  document.body.innerHTML = '';
  h.announce.mockReset();
  h.moveEventToSlot.mockReset();
});

const call = {
  id: 'p1',
  calendar_id: 'work',
  title: 'Call',
  start: new Date(2026, 4, 18, 9, 15).toISOString(),
  end: new Date(2026, 4, 18, 10, 0).toISOString(),
  all_day: false,
  recurrence: null,
} as unknown as CalendarEvent;

/** A drop of `event` on 20 May, the move reporting `landed` and `back`. */
async function dropOn20May(landed: string, back?: string[], fail?: Error) {
  h.moveEventToSlot.mockImplementation(
    async (
      _event: CalendarEvent,
      _dayKey: string,
      _minute: null,
      _scope: string,
      _calendar: unknown,
      options: {
        onLanded?: (start: string) => void;
        onSaved?: (saved: { deletions_not_restored?: string[] }) => void;
      },
    ) => {
      if (back) options.onSaved?.({ deletions_not_restored: back });
      options.onLanded?.(landed);
      if (fail) throw fail;
      return true;
    },
  );
  const { MonthView } = await import('./MonthView');
  const { container } = render(<MonthView />);
  const cell = [...container.querySelectorAll<HTMLElement>('.month-grid__cell')].find(
    (c) =>
      !c.classList.contains('month-grid__cell--outside') &&
      c.querySelector('.month-grid__date')?.textContent === '20',
  );
  if (!cell) throw new Error('no cell for 20 May');
  const store = new Map([['application/aperio-event', JSON.stringify(call)]]);
  const dataTransfer = {
    getData: (type: string) => store.get(type) ?? '',
    types: [...store.keys()],
  };
  await act(async () => {
    fireEvent.drop(cell, { dataTransfer });
  });
  expect(h.moveEventToSlot).toHaveBeenCalledTimes(1);
  return h.announce.mock.calls.at(-1)?.[0] as string;
}

describe('a drop on a day in the month view', () => {
  it('names the time where it moved on this device (K1)', async () => {
    const said = await dropOn20May(new Date(2026, 4, 20, 10, 15).toISOString());
    expect(said).toContain('jetzt um 10:15');
  });

  it('names only the day where the time stayed', async () => {
    const said = await dropOn20May(new Date(2026, 4, 20, 9, 15).toISOString());
    expect(said).not.toContain('jetzt');
    expect(said).toContain('20. Mai 2026');
  });

  it('names the moved time after the deleted occurrences that came back (253)', async () => {
    const said = await dropOn20May(new Date(2026, 4, 20, 10, 15).toISOString(), [
      new Date(2026, 4, 27, 9, 15).toISOString(),
    ]);
    expect(said).toContain('jetzt am 20. Mai 2026 um 10:15');
  });

  it('names the moved time after an original that stayed (277)', async () => {
    const said = await dropOn20May(
      new Date(2026, 4, 20, 10, 15).toISOString(),
      undefined,
      new OriginalKeptError({
        title: 'Call',
        original_left_in: { container: 'work', deletion: 'busy' },
      } as CalendarEvent),
    );
    expect(said).toContain('das Original in „work“');
    expect(said).toContain('„Call“ beginnt auf deinem Gerät jetzt am 20. Mai 2026 um 10:15');
  });

  it('names the moved time after a later step failed', async () => {
    const said = await dropOn20May(
      new Date(2026, 4, 20, 10, 15).toISOString(),
      undefined,
      { code: 'network', message: 'skip: forbidden: no' } as unknown as Error,
    );
    expect(said).toContain('„Call“ beginnt auf deinem Gerät jetzt am 20. Mai 2026 um 10:15');
  });
});
