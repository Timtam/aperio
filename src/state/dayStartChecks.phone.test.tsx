import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

import type { Task, TaskSave } from '@aperio/shared';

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
const PHONE_SPEECH = '../../mobile/src/a11y/speechHold';

const h = vi.hoisted(() => ({
  // The device's day.
  today: '2026-10-18',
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
  // The day each planner was asked for.
  days: [] as string[],
  // The review's reminder group of tasks planned for today.
  untimed: [] as Task[],
  // The settle of the accounts' caches held until the test lets it go.
  holdSettle: false,
  heldSettle: null as null | (() => void),
  // The next read of a day marker held until the test lets it go.
  holdFiredRead: false,
  heldFiredRead: null as null | (() => void),
  // The sentence VoiceOver is through with (`speechHold.ts`).
  finished: (() => {}) as (announcement: string) => void,
  // How the settle of the accounts' caches ends.
  settleAnswer: 'confirmed' as 'confirmed' | 'capped',
  // The store lists none of the selected lists.
  nothingListed: false,
}));

// React Native under both spellings: where mobile/node_modules is installed
// (a developer's machine), the module under test resolves it there.
const phone = vi.hoisted(() => ({
  reactNative: () => ({
    AccessibilityInfo: {
      announceForAccessibility: (message: string) => h.said.push(message),
      announceForAccessibilityWithOptions: (message: string) => h.said.push(message),
      isScreenReaderEnabled: async () => true,
      addEventListener: (_name: string, tell: (event: { announcement: string }) => void) => {
        h.finished = (announcement) => tell({ announcement });
        return { remove: () => {} };
      },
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
  todayIsoKey: () => h.today,
  shouldFireToday: (_trigger: unknown, fired: string | null, today: string) => fired !== today,
  filterDeadlinePinTargets: (tasks: Task[], _meFor: unknown, day?: string) => {
    h.days.push(`targets ${day}`);
    return h.pinTargets.filter((target) =>
      tasks.some((task) => task.id === target.id && task.scheduled_date !== day),
    );
  },
  planDayStart: (_tasks: Task[], _options: unknown, day?: string) => {
    h.days.push(`plan ${day}`);
    h.planned += 1;
    const todayTargets = h.todayTargets.filter((target) =>
      h.tasks.some((task) => task.id === target.id && task.scheduled_date !== day),
    );
    return {
      overdue: [],
      askRows: [],
      todayRows: todayTargets,
      backlogRows: [],
      todayTargets,
      backlogTargets: [],
      reminders: { untimed: h.untimed, dueToday: [], countdown: [] },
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
  updateTask: (task: Task, { by }: TaskSave) => {
    const land = () => {
      // Turned away it stays in the list of the pending changes.
      if (by === 'aperio') h.written.push(task.id);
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
vi.mock('../../mobile/src/api/accounts', () => ({ listAccounts: () => Promise.resolve([]) }));
vi.mock('../../mobile/src/api/pendingChanges', () => ({
  pendingChanges: () => Promise.resolve({ accounts: [], changes: [] }),
}));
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
  settleExternalCaches: () => {
    if (!h.holdSettle) return Promise.resolve(h.settleAnswer);
    h.holdSettle = false;
    return new Promise((resolve) => {
      h.heldSettle = () => resolve(h.settleAnswer);
    });
  },
}));
vi.mock('../../mobile/src/state/notify', () => ({ notify: () => Promise.resolve() }));
vi.mock('../../mobile/src/state/currentUser', () => ({
  meForTasks: () => Promise.resolve(() => null),
}));
vi.mock('../../mobile/src/state/dayStartFired', () => ({
  readFiredDayKey: (slot: string) => {
    const read = () => h.fired[slot] ?? null;
    if (!h.holdFiredRead) return Promise.resolve(read());
    h.holdFiredRead = false;
    return new Promise((resolve) => {
      h.heldFiredRead = () => resolve(read());
    });
  },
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
// Stable, as the store's callbacks are: a new one each render would start a
// pass on every render, and hide which trigger really starts it.
const refreshTaskLists = () => Promise.resolve();
const selected = new Set(['l1']);
const LISTS = [{ id: 'l1' }];
const NONE: typeof LISTS = [];
vi.mock('../../mobile/src/state/taskStoreContext', () => ({
  useTaskStore: () => ({
    invalidateData,
    selectedTaskListIds: selected,
    taskLists: h.nothingListed ? NONE : LISTS,
    taskListsLoading: h.loading,
    refreshTaskLists,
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
  closeReview: () => void;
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
const TAP_WAITS = 'dialogs.dayStartReview.tapWaitsTask';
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
  h.heldSettle?.();
  h.heldFiredRead?.();
  h.locked = false;
  h.loading = false;
  await settle();
  h.today = '2026-10-18';
  h.said.length = 0;
  h.open.clear();
  h.fired = {};
  h.written.length = 0;
  h.planned = 0;
  h.holdNextRead = false;
  h.heldRead = null;
  h.holdWriteOf = null;
  h.heldWrite = null;
  h.days.length = 0;
  h.untimed = [];
  h.holdSettle = false;
  h.heldSettle = null;
  h.holdFiredRead = false;
  h.heldFiredRead = null;
  h.settleAnswer = 'confirmed';
  h.nothingListed = false;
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

  it('opens the review only once what became of waiting changes was heard', async () => {
    const { sayWhole } = (await import(/* @vite-ignore */ PHONE_SPEECH)) as {
      sayWhole: (message: string) => Promise<void>;
    };
    h.surfaced = 1;
    const news = sayWhole('Arrived.');
    const view = await mount();
    await settle();
    await vi.waitFor(() => expect(h.said).toContain('Arrived.'));
    expect(h.written).toEqual(['p1', 's1']);
    expect(view.result.current.reviewOpen).toBe(false);
    await act(async () => {
      h.finished('Arrived.');
      await news;
    });
    await settle();
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it('closes the reminder lines as a sentence before the carry-over', async () => {
    h.untimed = [task('u1', { scheduled_date: '2026-10-18' })];
    h.surfaced = 1;
    const view = await mount();
    await settle();
    expect(view.result.current.reviewLead).toBe(
      `${PIN} dialogs.dayStartReview.reminders.untimedToday 1. ${CARRIED}`,
    );
  });

  it('leaves the morning open where none of the selected lists is there', async () => {
    h.nothingListed = true;
    const view = await mount();
    await settle();
    expect(h.written).toEqual([]);
    expect(h.fired).toEqual({});
    // The lists come back, and an unlock looks again.
    h.nothingListed = false;
    h.locked = true;
    view.rerender();
    h.locked = false;
    view.rerender();
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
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
    expect(h.said.at(-1)).toBe(TAP_WAITS);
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

  it('tells a tap that came while the pass ran that it waits, once the pass finds the task open', async () => {
    h.open.add('p1');
    h.holdNextRead = true;
    const view = await mount();
    await settle();
    // The tap comes while the pin reads: nothing waits yet.
    await act(async () => {
      h.tap?.();
    });
    await settle();
    expect(h.said).not.toContain(TAP_WAITS);
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    // The pin found p1 open: the pass waits, and says so to the tap, once.
    expect(h.written).toEqual([]);
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([TAP_WAITS]);
    expect(view.result.current.reviewOpen).toBe(false);
  });

  it('tells a tap that came while the pass ran of the wait once, also where the next pass waits again', async () => {
    h.open.add('p1');
    h.open.add('s1');
    h.holdNextRead = true;
    await mount();
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([TAP_WAITS]);
    // p1's screen closes: the pin writes, the carry-over waits for s1.
    h.open.delete('p1');
    await act(async () => {
      h.navigated?.();
    });
    await settle();
    expect(h.written).toEqual(['p1']);
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([TAP_WAITS, PIN]);
  });

  it('tells a tap nothing of a wait where no task is open', async () => {
    h.holdNextRead = true;
    const view = await mount();
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.said).not.toContain(TAP_WAITS);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it("uses a tap's opening up: a later pass does not open the review again", async () => {
    h.holdNextRead = true;
    const view = await mount();
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(view.result.current.reviewOpen).toBe(true);
    await act(async () => {
      view.result.current.closeReview();
    });
    // The next pass (an unlock) finds the day done.
    h.locked = true;
    view.rerender();
    h.locked = false;
    view.rerender();
    await settle();
    expect(view.result.current.reviewOpen).toBe(false);
  });

  it('reads afresh for a review a tap opens', async () => {
    const view = await mount();
    await settle();
    // The pass ran and opened nothing: the tap opens the review.
    invalidateData.mockClear();
    await act(async () => {
      h.tap?.();
    });
    await settle();
    expect(view.result.current.reviewOpen).toBe(true);
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });

  it('says what a later pass did where the review is open already, keeping its lead', async () => {
    h.surfaced = 1;
    const view = await mount();
    await settle();
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
    // A tap on the open review keeps the lead it has not said yet.
    await act(async () => {
      h.tap?.();
    });
    await settle();
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
    // The review stays open overnight; the next morning's pass pins and
    // carries again, with the review open.
    h.today = '2026-10-19';
    h.pinTargets = h.tasks.filter((now) => now.id === 'p1');
    // Nothing to carry today: its sentence differs from yesterday's lead.
    h.todayTargets = [];
    h.said.length = 0;
    await act(async () => {
      view.rerender();
    });
    h.locked = true;
    view.rerender();
    h.locked = false;
    view.rerender();
    await settle();
    expect(h.said).toEqual([CHECKING, PIN]);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it('opens the review again once it was closed', async () => {
    h.surfaced = 1;
    const view = await mount();
    await settle();
    expect(view.result.current.reviewOpen).toBe(true);
    await act(async () => {
      view.result.current.closeReview();
    });
    expect(view.result.current.reviewOpen).toBe(false);
    // The next morning's pass opens it anew, its sentence handed over.
    h.today = '2026-10-19';
    h.pinTargets = h.tasks.filter((now) => now.id === 'p1');
    h.todayTargets = h.tasks.filter((now) => now.id === 's1');
    h.said.length = 0;
    h.locked = true;
    view.rerender();
    h.locked = false;
    view.rerender();
    await settle();
    expect(h.said).toEqual([CHECKING]);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it("tells a tap during the pass that the carry-over waits, with the pin's sentence", async () => {
    h.open.add('s1');
    h.holdNextRead = true;
    const view = await mount();
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await settle();
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    // The pin wrote; the carry-over waits for s1's screen.
    expect(h.written).toEqual(['p1']);
    expect(h.fired.dayStartReview).toBeUndefined();
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([`${PIN} ${TAP_WAITS}`]);
    expect(view.result.current.reviewOpen).toBe(false);
    h.open.clear();
    await act(async () => {
      h.navigated?.();
    });
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(CARRIED);
  });

  it('tells a tap of the wait once, also where the pass waits again', async () => {
    h.open.add('p1');
    h.open.add('s1');
    const view = await mount();
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await settle();
    // p1's screen closes: the pin writes, the carry-over waits for s1.
    h.open.delete('p1');
    await act(async () => {
      h.navigated?.();
    });
    await settle();
    expect(h.written).toEqual(['p1']);
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([TAP_WAITS, PIN]);
    expect(view.result.current.reviewOpen).toBe(false);
  });

  it('tells a second tap during a later pass that it waits', async () => {
    h.open.add('p1');
    h.open.add('s1');
    await mount();
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await settle();
    // p1's screen closes: the next pass runs, and a second tap comes while
    // its pin reads; the carry-over then waits for s1.
    h.open.delete('p1');
    h.holdNextRead = true;
    await act(async () => {
      h.navigated?.();
    });
    await settle();
    await act(async () => {
      h.tap?.();
    });
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.written).toEqual(['p1']);
    expect(h.said.filter((line) => line !== CHECKING)).toEqual([TAP_WAITS, `${PIN} ${TAP_WAITS}`]);
  });

  it('holds a tap while only the pin waits, the review marked already', async () => {
    h.fired.dayStartReview = '2026-10-18';
    h.open.add('p1');
    const view = await mount();
    await settle();
    expect(h.written).toEqual([]);
    await act(async () => {
      h.tap?.();
    });
    await settle();
    expect(h.said.at(-1)).toBe(TAP_WAITS);
    expect(view.result.current.reviewOpen).toBe(false);
    h.open.clear();
    await act(async () => {
      h.navigated?.();
    });
    await settle();
    expect(h.written).toEqual(['p1']);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewLead).toBe(PIN);
  });

  it('drops what the lock held back where midnight passed while the caches settled', async () => {
    h.holdWriteOf = 'p1';
    const view = await mount();
    await settle();
    // The pin writes; the lock comes down while the review reads: the pin's
    // sentence is held for day 18.
    h.holdNextRead = true;
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    h.locked = true;
    view.rerender();
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.said).toEqual([CHECKING]);
    // Unlocked on day 18; the settle ends on day 19, which has nothing to do.
    h.holdSettle = true;
    h.locked = false;
    view.rerender();
    await settle();
    h.today = '2026-10-19';
    h.pinTargets = [];
    h.todayTargets = [];
    await act(async () => {
      h.heldSettle?.();
    });
    await settle();
    expect(h.said).toEqual([CHECKING, CHECKING]);
    expect(view.result.current.reviewOpen).toBe(false);
  });

  it('drops an opening the lock held back where midnight passed while the caches settled', async () => {
    // The caches stay unsure: the pin, finding nothing, keeps its marker.
    h.settleAnswer = 'capped';
    h.pinTargets = [];
    h.surfaced = 1;
    h.holdWriteOf = 's1';
    const view = await mount();
    await settle();
    // The lock comes down while the carry-over writes: the review's opening
    // is held for day 18.
    h.locked = true;
    view.rerender();
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    expect(h.fired.dayStartReview).toBe('2026-10-18');
    expect(view.result.current.reviewOpen).toBe(false);
    // Unlocked on day 18 (the pin still due); the settle ends on day 19,
    // which has nothing to show.
    h.holdSettle = true;
    h.locked = false;
    view.rerender();
    await settle();
    h.today = '2026-10-19';
    h.todayTargets = [];
    h.surfaced = 0;
    await act(async () => {
      h.heldSettle?.();
    });
    await settle();
    expect(h.days.at(-1)).toBe('plan 2026-10-19');
    expect(view.result.current.reviewOpen).toBe(false);
  });

  it('keeps the day it began on when it runs past midnight', async () => {
    h.holdNextRead = true;
    await mount();
    await settle();
    // Midnight passes while the pin reads.
    h.today = '2026-10-19';
    await act(async () => {
      h.heldRead?.();
    });
    await settle();
    expect(h.written).toEqual(['p1', 's1']);
    expect(h.fired).toEqual({ deadlinePin: '2026-10-18', dayStartReview: '2026-10-18' });
    // Its plans and the days it writes too.
    expect(h.days).toEqual(['targets 2026-10-18', 'plan 2026-10-18']);
    expect(h.tasks.map((t) => [t.id, t.scheduled_date])).toEqual([
      ['p1', '2026-10-18'],
      ['s1', '2026-10-18'],
    ]);
  });

  it('runs as the new day where midnight passed while the caches settled', async () => {
    h.holdSettle = true;
    await mount();
    await settle();
    h.today = '2026-10-19';
    await act(async () => {
      h.heldSettle?.();
    });
    await settle();
    expect(h.days).toEqual(['targets 2026-10-19', 'plan 2026-10-19']);
    expect(h.fired).toEqual({ deadlinePin: '2026-10-19', dayStartReview: '2026-10-19' });
    expect(h.tasks.map((t) => [t.id, t.scheduled_date])).toEqual([
      ['p1', '2026-10-19'],
      ['s1', '2026-10-19'],
    ]);
  });

  it('opens the review with the sentence of a pass that ends while the tap reads', async () => {
    h.holdWriteOf = 's1';
    const view = await mount();
    await settle();
    // The carry-over writes; a tap comes, and the pass ends while the tap
    // would still be reading whether the review is due.
    expect(h.heldWrite).not.toBeNull();
    h.holdFiredRead = true;
    await act(async () => {
      h.tap?.();
    });
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    await act(async () => {
      h.heldFiredRead?.();
    });
    await settle();
    expect(h.said).toEqual([CHECKING]);
    expect(view.result.current.reviewOpen).toBe(true);
    expect(view.result.current.reviewRequested).toBe(true);
    expect(view.result.current.reviewLead).toBe(`${PIN} ${CARRIED}`);
  });

  it('drops what the lock held back once the day has changed', async () => {
    h.surfaced = 1;
    h.holdWriteOf = 's1';
    const view = await mount();
    await settle();
    h.locked = true;
    view.rerender();
    await act(async () => {
      h.heldWrite?.();
    });
    await settle();
    expect(h.said).toEqual([CHECKING]);
    // Unlocked only the next day, where nothing is due to pin or carry.
    h.today = '2026-10-19';
    h.pinTargets = [];
    h.todayTargets = [];
    h.surfaced = 0;
    h.locked = false;
    view.rerender();
    await settle();
    expect(h.said).toEqual([CHECKING, CHECKING]);
    expect(view.result.current.reviewOpen).toBe(false);
  });
});
