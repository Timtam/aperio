import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

import type { Task } from '@aperio/shared';

/**
 * The phone's morning pass (`mobile/src/state/useDayStartChecks.ts`): the
 * deadline pin, then the review, as on the desktop. What the pass says goes
 * to the review it opens, for the review to say with its own first
 * announcement; nothing is said or opened under the app lock, and what the
 * lock held back comes after unlocking; a tap on the day-start notification
 * while the pass waits for an open task says so, and opens the review once
 * the pass has run. The phone has no test runner of its own, so its module
 * runs here.
 */

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_HOOK = '../../mobile/src/state/useDayStartChecks';

const h = vi.hoisted(() => ({
  said: [] as string[],
  locked: false,
  loading: false,
  // Task ids open on a screen.
  open: new Set<string>(),
  // The tasks the bridge holds, by list.
  tasks: [] as Task[],
  // What the pin would write.
  pinTargets: [] as Task[],
  // What the review plans: the carry-over to today, and what it surfaces.
  todayTargets: [] as Task[],
  surfaced: 0,
  planned: 0,
  fired: {} as Record<string, string>,
  written: [] as string[],
  // A list read held until the test lets it go (`holdNextRead`).
  holdNextRead: false,
  heldRead: null as null | (() => void),
  // The write of this task held until the test lets it go.
  holdWriteOf: null as string | null,
  heldWrite: null as null | (() => void),
  // The day-start notification's tap, and the navigation listener.
  tap: null as null | (() => void),
  navigated: null as null | (() => void),
}));

// React Native under both spellings: where mobile/node_modules is installed
// (a developer's machine), the module under test resolves it there.
const phone = vi.hoisted(() => ({
  reactNative: () => ({
    AccessibilityInfo: {
      announceForAccessibility: (message: string) => h.said.push(message),
    },
    AppState: { addEventListener: () => ({ remove: () => {} }) },
    Platform: { OS: 'ios' },
  }),
}));
vi.mock('react-native', phone.reactNative);
vi.mock('../../mobile/node_modules/react-native', phone.reactNative);
vi.mock('../../mobile/i18n', () => ({
  default: {
    t: (key: string, values?: { count?: number }) => `${key} ${values?.count ?? ''}`.trim(),
  },
}));
vi.mock('@aperio/shared', async () => ({
  ...(await vi.importActual<typeof import('@aperio/shared')>('@aperio/shared')),
  todayIsoKey: () => '2026-10-18',
  shouldFireToday: (_trigger: unknown, fired: string | null, today: string) => fired !== today,
  filterDeadlinePinTargets: (tasks: Task[]) =>
    h.pinTargets.filter((target) =>
      tasks.some((task) => task.id === target.id && task.scheduled_date !== '2026-10-18'),
    ),
  planDayStart: () => {
    h.planned += 1;
    const todayTargets = h.todayTargets.filter((target) =>
      h.tasks.some((task) => task.id === target.id && task.scheduled_date !== '2026-10-18'),
    );
    return {
      overdue: [],
      askRows: [],
      todayRows: todayTargets,
      backlogRows: [],
      todayTargets,
      backlogTargets: [],
      reminders: { untimed: [], dueToday: [], countdown: [] },
      surfaced: h.surfaced,
    };
  },
}));
vi.mock('../../mobile/src/api/client', () => ({
  getTaskById: (id: string) => Promise.resolve(h.tasks.find((task) => task.id === id) ?? null),
  getTasks: (listId: string) => {
    const read = () => h.tasks.filter((task) => task.list_id === listId);
    if (!h.holdNextRead) return Promise.resolve(read());
    h.holdNextRead = false;
    return new Promise((resolve) => {
      h.heldRead = () => resolve(read());
    });
  },
  listTaskLists: () => Promise.resolve([{ id: 'l1', account_id: 'a' }]),
  updateTask: (task: Task) => {
    const land = () => {
      h.written.push(task.id);
      h.tasks = h.tasks.map((now) => (now.id === task.id ? task : now));
      return task;
    };
    if (h.holdWriteOf !== task.id) return Promise.resolve(land());
    h.holdWriteOf = null;
    return new Promise((resolve) => {
      h.heldWrite = () => resolve(land());
    });
  },
}));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: () => Promise.resolve() }));
vi.mock('../../mobile/src/navigation/navigationRef', () => ({
  navigationRef: {
    isReady: () => true,
    getRootState: () => ({}),
    addListener: (_event: string, listener: () => void) => {
      h.navigated = listener;
      return () => {};
    },
  },
}));
vi.mock('../../mobile/src/navigation/taskOpenIn', () => ({
  taskOpenIn: (_state: unknown, task: Task) => h.open.has(task.id),
}));
vi.mock('../../mobile/src/reminders/dayStartSchedule', () => ({
  // The scheduler posts the notification: the pass posts none of its own.
  dayStartPreschedulesOsNotification: () => true,
}));
vi.mock('../../mobile/src/state/appLockContext', () => ({
  useAppLockLocked: () => h.locked,
}));
vi.mock('../../mobile/src/state/cacheSettle', () => ({
  settleExternalCaches: () => Promise.resolve('confirmed'),
}));
vi.mock('../../mobile/src/state/notify', () => ({ notify: () => Promise.resolve() }));
vi.mock('../../mobile/src/state/currentUser', () => ({
  currentUserForList: () => Promise.resolve(null),
}));
vi.mock('../../mobile/src/state/dayStartFired', () => ({
  readFiredDayKey: (slot: string) => Promise.resolve(h.fired[slot] ?? null),
  writeFiredDayKey: (slot: string, day: string) => {
    h.fired[slot] = day;
    return Promise.resolve();
  },
}));
vi.mock('../../mobile/src/state/dayStartRequest', () => ({
  onDayStartReviewRequests: (handlers: { open: () => void }) => {
    h.tap = handlers.open;
    return () => {};
  },
}));
vi.mock('../../mobile/src/state/dayStartSnooze', () => ({
  isDayStartReviewSnoozed: () => Promise.resolve(false),
}));
vi.mock('../../mobile/src/state/deviceAccessGate', () => ({
  whenDeviceAccessSettled: () => Promise.resolve(),
}));
vi.mock('../../mobile/src/state/startupGate', () => ({
  whenStartupSettled: (_key: string, run: () => void) => run(),
}));
vi.mock('../../mobile/src/state/taskBehaviour', () => ({
  readTaskBehaviour: () =>
    Promise.resolve({
      dayStartTrigger: '00:00',
      remindUntimedToday: false,
      remindDeadlineArrived: false,
      remindDeadlineCountdown: false,
      deadlineCountdownDays: 3,
    }),
  effectiveForList: () => ({}),
}));
const invalidateData = vi.fn();
const selected = new Set(['l1']);
vi.mock('../../mobile/src/state/taskStoreContext', () => ({
  useTaskStore: () => ({
    invalidateData,
    selectedTaskListIds: selected,
    taskListsLoading: h.loading,
    refreshTaskLists: () => Promise.resolve(),
  }),
}));

function task(id: string, extra: Partial<Task> = {}): Task {
  return {
    id,
    list_id: 'l1',
    status: 'open',
    scheduled_date: '2026-10-17',
    deadline_date: null,
    ...extra,
  } as Task;
}

type Checks = {
  reviewOpen: boolean;
  reviewRequested: boolean;
  reviewLead: string | null;
};

async function mount() {
  const { useDayStartChecks } = (await import(/* @vite-ignore */ PHONE_HOOK)) as {
    useDayStartChecks: () => Checks;
  };
  return renderHook(() => useDayStartChecks());
}

/** Let every read, write and timer in flight move on. */
async function settle() {
  for (let i = 0; i < 8; i += 1) {
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  }
}

const PIN = 'dialogs.deadlinePin.announce 1';
const CARRIED = 'dialogs.dayStartReview.carryOver.autoToday 1';
const CHECKING = 'dialogs.dayStartReview.checking';

beforeEach(() => {
  // A pinned task due today, and a slipped one its list carries to today.
  const due = task('p1', { scheduled_date: null, deadline_date: '2026-10-18' });
  const slipped = task('s1');
  h.tasks = [due, slipped];
  h.pinTargets = [due];
  h.todayTargets = [slipped];
  h.surfaced = 0;
});

afterEach(async () => {
  // Every pass ends before the next test.
  h.heldRead?.();
  h.heldWrite?.();
  h.locked = false;
  h.loading = false;
  await settle();
  h.said.length = 0;
  h.open.clear();
  h.fired = {};
  h.written.length = 0;
  h.planned = 0;
  h.holdNextRead = false;
  h.heldRead = null;
  h.holdWriteOf = null;
  h.heldWrite = null;
  invalidateData.mockClear();
});

describe("the phone's morning pass", () => {
  it('hands the review it opens the whole sentence', async () => {
    h.surfaced = 1;
    const view = await mount();
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.said).toEqual([CHECKING]);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it('says the whole sentence where it opens no review', async () => {
    await mount();
    await settle();
    expect(h.said).toEqual([CHECKING, `${PIN} ${CARRIED}`]);
  });

  it('says and opens nothing under the lock, and all of it once unlocked', async () => {
    h.surfaced = 1;
    h.holdWriteOf = 's1';
    const view = await mount();
    await settle();
    // The carry-over writes; the lock comes down meanwhile.
    expect(h.heldWrite).not.toBeNull();
    h.locked = true;
    view.rerender();
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.said).toEqual([CHECKING]);
    expect(view.result.current.reviewOpen).toBe(false);
    h.locked = false;
    view.rerender();
    await settle();
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it('runs the review only after the pin, where the lock stopped the pin', async () => {
    h.holdNextRead = true;
    const view = await mount();
    await settle();
    // The pin reads; the lock comes down meanwhile.
    h.locked = true;
    view.rerender();
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.written).toEqual([]);
    expect(h.planned).toBe(0);
    expect(h.fired).toEqual({});
    h.locked = false;
    view.rerender();
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.said).toEqual([CHECKING, CHECKING, `${PIN} ${CARRIED}`]);
  });

  it('pins and reviews where the lock came and went while the pin read', async () => {
    h.holdNextRead = true;
    const view = await mount();
    await settle();
    // The cover comes and goes (Control Center) while the pin reads.
    h.locked = true;
    view.rerender();
    h.locked = false;
    view.rerender();
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.said.at(-1)).toBe(`${PIN} ${CARRIED}`);
  });

  it("says the pin's sentence with the review's where the lock stopped the review", async () => {
    h.holdWriteOf = 'p1';
    const view = await mount();
    await settle();
    // The pin's write is out: the review's read will be held.
    h.holdNextRead = true;
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    expect(h.written).toEqual(['p1']);
    // The lock comes down while the review reads.
    h.locked = true;
    view.rerender();
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.fired.dayStartReview).toBeUndefined();
    expect(h.said).toEqual([CHECKING]);
    h.locked = false;
    view.rerender();
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.said.at(-1)).toBe(`${PIN} ${CARRIED}`);
  });

  it("says the pin's sentence with the review's where the lock came and went while it read", async () => {
    h.holdWriteOf = 'p1';
    const view = await mount();
    await settle();
    h.holdNextRead = true;
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    // The cover comes and goes while the review reads: the review runs,
    // saying the pin's sentence with its own.
    h.locked = true;
    view.rerender();
    h.locked = false;
    view.rerender();
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([`${PIN} ${CARRIED}`]);
  });

  it('says a tap waits for an open task, and opens the review once the pass ran', async () => {
    h.open.add('p1');
    const view = await mount();
    await settle();
    // The pin waits for p1's screen.
    expect(h.written).toEqual([]);
    await act(async () => {
      h.tap?.();
    });
    await settle();
    expect(h.said.at(-1)).toBe('dialogs.dayStartReview.tapWaitsTask');
    expect(view.result.current.reviewOpen).toBe(false);
    h.open.clear();
    await act(async () => {
      h.navigated?.();
    });
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewRequested).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it("keeps a tap for the pass that follows the store's hydration", async () => {
    h.loading = true;
    const view = await mount();
    await act(async () => {
      h.tap?.();
    });
    await settle();
    expect(h.written).toEqual([]);
    expect(view.result.current.reviewOpen).toBe(false);
    h.loading = false;
    view.rerender();
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });
});
