import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';

import {
  type CalendarView,
  calendarView,
  localTimeZone,
  taskBehind,
  tasksOn,
} from '@aperio/shared';

import type { CalendarEvent, Task } from '../api/types';

/**
 * Regression for the "count flashes on every page step" report: on a step to
 * another range the hook's state still held the PREVIOUS range's days for one
 * render — the render before the effect re-seeded it — so a paged-to week
 * first showed (and a screen reader first announced) whatever of the old range
 * reached into it, then the real set. A range read before must be there on the
 * very first render after the step; one never read must be empty and loading.
 */

const calendarWindow = vi.hoisted(() => vi.fn());
vi.mock('../api/client', () => ({ calendarWindow }));
vi.mock('./calendarStoreContext', () => ({
  useCalendarStore: () => ({
    selectedCalendarIds: new Set(['a', 'b']),
    calendars: [],
    calendarsLoading: false,
    selectedTaskListIds: stored.lists,
    taskLists: [],
    taskListsLoading: stored.listing,
  }),
}));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({ dataVersion: stored.version }),
}));
vi.mock('./viewStateContext', () => ({
  useViewState: () => ({ focusedCalendarId: null }),
}));
vi.mock('./useSettings', () => ({
  useStoredSettings: () => ({
    showCancelledEvents: stored.shown,
    finishedInCalendar: stored.finished,
    priorityScale: 'three',
  }),
}));

import { windowOf } from '@aperio/shared/testing/calendarWindow';
import { __resetCalendarViewsForTests, useCalendarView } from './useCalendarView';

const stored = vi.hoisted(() => ({
  shown: true,
  version: 0,
  lists: new Set(['L2', 'L1']),
  listing: false,
  finished: [] as string[],
}));

function event(id: string, start: string): CalendarEvent {
  return {
    id,
    calendar_id: 'a',
    title: id,
    start,
    end: start,
    all_day: false,
    cancelled: false,
  } as unknown as CalendarEvent;
}

const WEEK_1 = {
  start: new Date('2026-06-01T00:00:00.000Z'),
  end: new Date('2026-06-07T23:59:59.999Z'),
};
const WEEK_2 = {
  start: new Date('2026-06-08T00:00:00.000Z'),
  end: new Date('2026-06-14T23:59:59.999Z'),
};
const WEEK_3 = {
  start: new Date('2026-06-15T00:00:00.000Z'),
  end: new Date('2026-06-21T23:59:59.999Z'),
};

const FIXTURES: Record<string, CalendarEvent[]> = {
  [WEEK_1.start.toISOString()]: [
    event('w1-a1', '2026-06-02T09:00:00.000Z'),
    event('w1-a2', '2026-06-03T09:00:00.000Z'),
    event('w1-b1', '2026-06-05T09:00:00.000Z'),
  ],
  [WEEK_2.start.toISOString()]: [event('w2-a1', '2026-06-09T09:00:00.000Z')],
};

beforeEach(() => {
  __resetCalendarViewsForTests();
  calendarWindow
    .mockReset()
    .mockImplementation(async ({ start }: { start: string }) => windowOf(FIXTURES[start] ?? []));
});

/** The events a view shows, sorted. */
const idsOf = ({ rows }: CalendarView) => [...rows.values()].map(({ event }) => event.id).sort();

/** Every render's output, in order — `result.current` only shows the LAST
 *  render, and under act the effect's re-seed has already flushed by then.
 *  The screen reader hears the FIRST render after a key change (the commit
 *  React paints before running effects), so that is what the tests read. */
function renderLogged() {
  const log: { loading: boolean; ids: string[] }[] = [];
  const hook = renderHook(
    ({ range }: { range: { start: Date; end: Date } }) => {
      const shown = useCalendarView(range);
      log.push({ loading: shown.loading, ids: idsOf(shown.view) });
      return shown;
    },
    { initialProps: { range: WEEK_1 } },
  );
  return { ...hook, log };
}

it('reads again once the host shows the cancelled ones, or no longer does', async () => {
  const { result, rerender, log } = renderLogged();
  await waitFor(() => expect(result.current.loading).toBe(false));
  rerender({ range: WEEK_2 });
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(calendarWindow).toHaveBeenCalledTimes(2);
  try {
    stored.shown = false;
    rerender({ range: WEEK_2 });
    await waitFor(() => expect(calendarWindow).toHaveBeenCalledTimes(3));
    // A week read before may show what is hidden now: it is read anew, not shown first.
    const before = log.length;
    rerender({ range: WEEK_1 });
    expect(log[before]).toEqual({ loading: true, ids: [] });
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(calendarWindow).toHaveBeenCalledTimes(4);
  } finally {
    stored.shown = true;
  }
});

it('asks once for all calendars that are on', async () => {
  const { result } = renderLogged();
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(calendarWindow.mock.calls).toEqual([
    [
      {
        calendar_ids: ['a', 'b'],
        list_ids: [],
        start: WEEK_1.start.toISOString(),
        end: WEEK_1.end.toISOString(),
        device: localTimeZone(),
        language: 'de',
      },
    ],
  ]);
});

describe('with tasks', () => {
  const task = (id: string) => ({ id, title: id, scheduled_date: '2026-06-02' }) as Task;
  const renderTasks = () =>
    renderHook(() => {
      const { view, loading } = useCalendarView(WEEK_1, { tasks: true });
      return { titles: tasksOn(view, '2026-06-02').map((it) => it.task.title), loading };
    });
  beforeEach(() => {
    calendarWindow.mockImplementation(async () => windowOf([], { tasks: [task('Post')] }));
  });

  it('asks for the lists that are on, once they are known', async () => {
    stored.listing = true;
    const { result, rerender } = renderTasks();
    await act(async () => {});
    expect(calendarWindow).not.toHaveBeenCalled();
    expect(result.current).toEqual({ titles: [], loading: true });
    stored.listing = false;
    rerender();
    await waitFor(() => expect(result.current).toEqual({ titles: ['Post'], loading: false }));
    expect(calendarWindow.mock.calls).toEqual([
      [expect.objectContaining({ calendar_ids: ['a', 'b'], list_ids: ['L1', 'L2'] })],
    ]);
  });

  it('shows no tasks of lists that were on when another week was read', async () => {
    const { result, rerender } = renderHook(
      ({ range }) => {
        const { view, loading } = useCalendarView(range, { tasks: true });
        return { titles: tasksOn(view, '2026-06-02').map((it) => it.task.title), loading };
      },
      { initialProps: { range: WEEK_1 } },
    );
    await waitFor(() => expect(result.current.titles).toEqual(['Post']));
    rerender({ range: WEEK_2 });
    await waitFor(() => expect(calendarWindow).toHaveBeenCalledTimes(2));
    await act(async () => {});
    const lists = stored.lists;
    try {
      stored.lists = new Set(['L3']);
      rerender({ range: WEEK_2 });
      await waitFor(() => expect(calendarWindow).toHaveBeenCalledTimes(3));
      rerender({ range: WEEK_1 });
      expect(result.current).toEqual({ titles: [], loading: true });
      await act(async () => {});
    } finally {
      stored.lists = lists;
    }
  });

  it('knows the stored task behind a turn to come', () => {
    const post = task('Post');
    const turns = { Post: ['2026-06-05'] };
    const view = calendarView(windowOf([], { tasks: [post], turns }));
    const [{ task: turn }] = tasksOn(view, '2026-06-05');
    expect(turn).toMatchObject({ title: 'Post', scheduled_date: '2026-06-05' });
    expect(turn.id).not.toBe('Post');
    // How far its subtasks are is said of the turn that stands there now.
    const progress = { done: 2, total: 3 };
    const window = windowOf([], { tasks: [post], turns });
    const half = window.tasks.map((it) => ({ ...it, below: progress }));
    const now = calendarView({ ...window, tasks: half });
    expect(tasksOn(now, '2026-06-02')[0].below).toEqual(progress);
    expect(tasksOn(now, '2026-06-05')[0].below).toBeNull();
    expect(taskBehind(view, turn)).toBe(post);
    // One that is in no list on show is the only one there is.
    const elsewhere = task('Elsewhere');
    expect(taskBehind(view, elsewhere)).toBe(elsewhere);
  });

  it('reads again once a list keeps its finished tasks in the calendar', async () => {
    const { result, rerender } = renderTasks();
    await waitFor(() => expect(result.current.titles).toEqual(['Post']));
    calendarWindow.mockImplementation(async () =>
      windowOf([], { tasks: [task('Post'), task('Müll')] }),
    );
    try {
      stored.finished = ['L1'];
      rerender();
      // Until then what was there stays, and the entry you are on with it.
      expect(result.current).toEqual({ titles: ['Post'], loading: false });
      await waitFor(() => expect(result.current.titles).toEqual(['Post', 'Müll']));
    } finally {
      stored.finished = [];
    }
  });
});

it('asks about two that look alike on no day read before one of them was answered for', async () => {
  const day = '2026-06-02';
  calendarWindow.mockImplementation(async ({ start }: { start: string }) => {
    const window = windowOf(FIXTURES[start] ?? []);
    const days = window.days.map((it) => (it.day === day ? { ...it, look_alike: [0, 1] } : it));
    return { ...window, days };
  });
  const { result, rerender } = renderHook(
    ({ range }: { range: { start: Date; end: Date } }) => useCalendarView(range),
    { initialProps: { range: WEEK_1 } },
  );
  const asked = () => result.current.view.lookAlikes.get(day)?.map(({ id }) => id);
  await waitFor(() => expect(asked()).toEqual(['w1-a1', 'w1-a2']));
  rerender({ range: WEEK_2 });
  await waitFor(() => expect(result.current.loading).toBe(false));
  // Read before, it is asked at once.
  calendarWindow.mockReturnValue(new Promise(() => {}));
  rerender({ range: WEEK_1 });
  expect(asked()).toEqual(['w1-a1', 'w1-a2']);
  rerender({ range: WEEK_2 });
  stored.version += 1;
  rerender({ range: WEEK_1 });
  expect(asked()).toBeUndefined();
  expect(idsOf(result.current.view)).toHaveLength(3);
});

it('keeps what it showed where the calendars cannot be read again', async () => {
  const { result, rerender, log } = renderLogged();
  await waitFor(() => expect(result.current.loading).toBe(false));
  rerender({ range: WEEK_2 });
  await waitFor(() => expect(result.current.loading).toBe(false));
  const warned = vi.spyOn(console, 'warn').mockImplementation(() => {});
  calendarWindow.mockRejectedValue(new Error('locked'));
  rerender({ range: WEEK_1 });
  await waitFor(() => expect(warned).toHaveBeenCalledTimes(1));
  await act(async () => {});
  expect(log[log.length - 1]).toEqual({ loading: false, ids: ['w1-a1', 'w1-a2', 'w1-b1'] });
  warned.mockRestore();
});

describe('stepping to another range', () => {
  it('renders a warm range from the cache on the first render after paging', async () => {
    const { result, rerender, log } = renderLogged();
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(idsOf(result.current.view)).toEqual(['w1-a1', 'w1-a2', 'w1-b1']);

    rerender({ range: WEEK_2 });
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(idsOf(result.current.view)).toEqual(['w2-a1']);

    // Page BACK: the very first render after the key change must already be
    // week 1's cached batch — not week 2's single event under week 1's days.
    const before = log.length;
    rerender({ range: WEEK_1 });
    expect(log[before]).toEqual({
      loading: false,
      ids: ['w1-a1', 'w1-a2', 'w1-b1'],
    });
    // Let the background revalidation of the warm key land inside act.
    await act(async () => {});
  });

  it('renders a cold range as empty and loading, never the previous range', async () => {
    const { result, rerender } = renderHook(
      ({ range }: { range: { start: Date; end: Date } }) => useCalendarView(range),
      { initialProps: { range: WEEK_1 } },
    );
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(idsOf(result.current.view)).toHaveLength(3);

    rerender({ range: WEEK_3 });
    // Synchronously after the key change: no stale week-1 rows.
    expect(idsOf(result.current.view)).toEqual([]);
    expect(result.current.loading).toBe(true);
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(idsOf(result.current.view)).toEqual([]);
  });
});
