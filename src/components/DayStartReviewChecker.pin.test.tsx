import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';

/**
 * The morning's pass pins tasks due today first (`pinToToday`), writing them
 * one after the other, as the phone does (`runDeadlinePin` in
 * mobile/src/state/useDayStartChecks.ts): side by side, many pinned tasks set
 * off the provider's throttling by themselves. A refused task lets the others
 * go, a busy provider too, as a write that cannot go now is kept on this
 * device, and each write reads the task afresh: left alone while a dialog has it open, else written onto
 * that copy. Then the review plans from what the pin wrote.
 */

type Row = {
  id: string;
  list_id: string;
  title?: string;
  deadline_date: string;
  scheduled_date: string | null;
};

const BUSY = coreError(Facts.busy());

const h = vi.hoisted(() => {
  const fresh = (): Row[] => [
    { id: 't1', list_id: 'l1', deadline_date: '2026-10-18', scheduled_date: null },
    { id: 't2', list_id: 'l1', deadline_date: '2026-10-18', scheduled_date: null },
    { id: 't3', list_id: 'l2', deadline_date: '2026-10-18', scheduled_date: null },
  ];
  return {
    fresh,
    sent: [] as Row[],
    answers: [] as ((err?: unknown) => void)[],
    targets: fresh(),
    // What a fresh read finds (`readTaskNow`).
    store: fresh(),
    // What the review planned from.
    plannedFrom: null as Row[] | null,
    lists: new Map([
      ['l1', { id: 'l1', account_id: 'a' }],
      ['l2', { id: 'l2', account_id: 'b' }],
    ]),
    dialog: {
      mode: { kind: 'none' } as { kind: string; task?: Row },
      frames: undefined as { kind: string; task?: Row }[] | undefined,
      openDayStartReview: vi.fn(),
      invalidateData: vi.fn(),
    },
    said: [] as string[],
    // What the review plans, past the defaults (`planDayStart`).
    plan: null as null | Record<string, unknown>,
    // The day markers written, in order.
    fired: [] as string[],
    // The day each marker was written with.
    firedOn: {} as Record<string, string>,
    // The task as the host saves it: the copy sent, unless a test says.
    saveAs: null as null | ((task: Row) => Row),
    // Reads of a list's tasks held until the test lets them go.
    holdReads: false,
    releases: [] as (() => void)[],
    snoozed: false,
    // Local tasks: a read by id finds them, in whichever list they are now.
    local: false,
    // The device's day, the day the app's hook names, and the day each
    // planner was asked for.
    clock: '2026-10-18',
    hookDay: '2026-10-18',
    days: [] as string[],
  };
});

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: { task: Row }) => {
    if (cmd === 'pending_changes') return Promise.resolve({ accounts: [], changes: [] });
    if (cmd === 'list_accounts') return Promise.resolve([]);
    if (cmd !== 'update_task') return Promise.resolve(null);
    h.sent.push(args.task);
    return new Promise((resolve, reject) =>
      // The task as saved, as the host answers.
      h.answers.push((err) =>
        err === undefined ? resolve(h.saveAs ? h.saveAs(args.task) : args.task) : reject(err),
      ),
    );
  },
}));
vi.mock('../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api/client')>()),
  getTaskById: (id: string) =>
    Promise.resolve(h.local ? (h.store.find((task) => task.id === id) ?? null) : null),
  getTasks: (listId: string) => {
    const read = () => h.store.filter((task) => task.list_id === listId);
    if (!h.holdReads) return Promise.resolve(read());
    return new Promise((resolve) => h.releases.push(() => resolve(read())));
  },
}));
vi.mock('@aperio/shared', async () => ({
  ...(await vi.importActual<typeof import('@aperio/shared')>('@aperio/shared')),
  filterDeadlinePinTargets: (tasks: Row[], _meFor: unknown, day?: string) => {
    h.days.push(`targets ${day}`);
    return h.targets.filter((target) =>
      tasks.some((task) => task === target && task.scheduled_date !== '2026-10-18'),
    );
  },
  planDayStart: (tasks: Row[], _options: unknown, day?: string) => {
    h.days.push(`plan ${day}`);
    h.plannedFrom = tasks;
    return {
      todayRows: [],
      backlogRows: [],
      todayTargets: [],
      backlogTargets: [],
      reminders: { untimed: [], dueToday: [], countdown: [] },
      surfaced: 0,
      ...h.plan,
    };
  },
}));
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, values?: { count?: number }) => `${key} ${values?.count ?? ''}`.trim(),
  }),
}));
vi.mock('../intl/taskDay', () => ({ todayIsoKey: () => h.clock }));
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({ tasks: h.targets, loading: false, taskListById: h.lists }),
}));
vi.mock('../state/currentUser', () => ({
  useCurrentUserByList: () => ({ l1: null, l2: null, l3: null }),
}));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => h.dialog }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => h.said.push(message),
}));
vi.mock('../state/toastContext', () => ({ useToast: () => ({ showToast: () => '' }) }));
vi.mock('../state/notify', () => ({ notify: () => Promise.resolve() }));
vi.mock('./dayStartReview', () => ({ isDayStartReviewSnoozed: () => h.snoozed }));
vi.mock('../hooks/useCurrentDayKey', () => ({
  readFiredDayKey: () => null,
  shouldFireToday: (_trigger: unknown, fired: string | null, today: string) => fired !== today,
  useCurrentDayKey: () => h.hookDay,
  writeFiredDayKey: (key: string, day: string) => {
    h.fired.push(key);
    h.firedOn[key] = day;
  },
}));
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    effectiveForList: () => ({}),
    dayStartTrigger: 'immediate',
    hydrating: false,
    remindUntimedToday: false,
    remindDeadlineArrived: false,
    remindDeadlineCountdown: false,
    deadlineCountdownDays: 3,
  }),
}));

import { DayStartReviewChecker } from './DayStartReviewChecker';
import { Facts, coreError } from '../testing/coreErrors';

// A failed batch goes to the log only (`console.warn`), as before.
const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});

afterEach(() => {
  warn.mockClear();
  h.sent.length = 0;
  h.answers.length = 0;
  h.targets = h.fresh();
  h.store = h.fresh();
  h.plannedFrom = null;
  h.dialog.mode = { kind: 'none' };
  h.dialog.frames = undefined;
  h.dialog.openDayStartReview.mockClear();
  h.dialog.invalidateData.mockClear();
  h.said.length = 0;
  h.snoozed = false;
  h.local = false;
  h.plan = null;
  h.fired.length = 0;
  h.firedOn = {};
  h.saveAs = null;
  h.holdReads = false;
  h.releases.length = 0;
  h.clock = '2026-10-18';
  h.hookDay = '2026-10-18';
  h.days.length = 0;
});

/** Let every read and write in flight move on. */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

/** Answer the write in flight (a refusal when `err` is given) and let the
 *  batch send its next one. */
async function answer(err?: unknown) {
  await act(async () => {
    h.answers.shift()?.(err);
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

const ids = () => h.sent.map((task) => task.id);

describe('the silent deadline pin', () => {
  it('writes one task after the other', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    expect(ids()).toEqual(['t1']);
    for (const next of [['t1', 't2'], ['t1', 't2', 't3']]) {
      await answer();
      expect(ids()).toEqual(next);
    }
    await answer();
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 3']);
    // Each write that lands has the window read its tasks again.
    expect(h.dialog.invalidateData).toHaveBeenCalledTimes(3);
  });

  it('lets the other tasks go after one is refused', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    await answer({ code: 'not_found', message: 'gone' });
    await answer();
    await answer();
    expect(ids()).toEqual(['t1', 't2', 't3']);
    // Not every task was pinned: nothing said, the rows read again.
    expect(h.said).toEqual([]);
    expect(h.dialog.invalidateData).toHaveBeenCalledTimes(2);
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it('goes on after a busy provider: what cannot go now is kept on this device', async () => {
    // A second list on the first account, whose provider is busy.
    h.lists.set('l3', { id: 'l3', account_id: 'a' });
    h.targets = [
      ...h.fresh(),
      { id: 't4', list_id: 'l3', deadline_date: '2026-10-18', scheduled_date: null },
    ];
    h.store = h.targets.map((task) => ({ ...task }));
    try {
      render(<DayStartReviewChecker />);
      await settle();
      await answer(BUSY);
      await answer();
      await answer();
      await answer();
      expect(ids()).toEqual(['t1', 't2', 't3', 't4']);
      expect(h.answers).toEqual([]);
      expect(h.said).toEqual([]);
    } finally {
      h.lists.delete('l3');
    }
  });

  it('leaves a task alone that a dialog opened meanwhile', async () => {
    const view = render(<DayStartReviewChecker />);
    await settle();
    h.dialog.mode = { kind: 'task', task: h.store[1] };
    view.rerender(<DayStartReviewChecker />);
    await answer();
    expect(ids()).toEqual(['t1', 't3']);
    await answer();
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 2']);
  });

  it("sees an editor under a write's wait, and one planning the task", async () => {
    const view = render(<DayStartReviewChecker />);
    await settle();
    h.dialog.frames = [
      { kind: 'task', task: h.store[1] },
      { kind: 'planTask', task: h.store[2] },
      { kind: 'stepWrite' },
    ];
    h.dialog.mode = h.dialog.frames[2];
    view.rerender(<DayStartReviewChecker />);
    await answer();
    expect(ids()).toEqual(['t1']);
  });

  it('leaves a task alone that the user planned meanwhile, or moved, and counts what it wrote', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    h.store = h.store.map((task) =>
      task.id === 't2'
        ? { ...task, scheduled_date: '2026-10-20' }
        : // The same id, now in another list.
          task.id === 't3'
          ? { ...task, list_id: 'l1' }
          : task,
    );
    await answer();
    expect(ids()).toEqual(['t1']);
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 1']);
  });

  it('leaves alone a local task moved to another list meanwhile', async () => {
    h.local = true;
    render(<DayStartReviewChecker />);
    await settle();
    h.store = h.store.map((task) => (task.id === 't2' ? { ...task, list_id: 'l2' } : task));
    await answer();
    expect(ids()).toEqual(['t1', 't3']);
  });

  it('writes onto a fresh read of the task', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    // The user renames t2 while t1 is on its way.
    h.store = h.store.map((task) => (task.id === 't2' ? { ...task, title: 'renamed' } : task));
    await answer();
    expect(h.sent[1]).toMatchObject({ id: 't2', title: 'renamed', scheduled_date: '2026-10-18' });
  });

  it('runs before the review, which plans from what the pin wrote', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    expect(h.plannedFrom).toBeNull();
    await answer();
    await answer({ code: 'not_found', message: 'gone' });
    await answer();
    // t1 and t3 are on today; t2 stays as it was, for the review to carry.
    expect(h.plannedFrom?.map((task) => [task.id, task.scheduled_date])).toEqual([
      ['t1', '2026-10-18'],
      ['t2', null],
      ['t3', '2026-10-18'],
    ]);
  });

  it('says the pin, the reminders and the carry-over in one sentence', async () => {
    // A slipped task its list carries to today, and one reminder line.
    const slipped = {
      id: 't9',
      list_id: 'l1',
      deadline_date: '2026-10-30',
      scheduled_date: '2026-10-17',
    };
    h.store.push(slipped);
    h.plan = {
      todayRows: [slipped],
      todayTargets: [slipped],
      reminders: { untimed: [slipped], dueToday: [], countdown: [] },
    };
    render(<DayStartReviewChecker />);
    await settle();
    await answer();
    await answer();
    await answer();
    expect(h.said).toEqual([]);
    await answer();
    // One announcement once the carry-over is done: a second would cut the
    // first off.
    expect(h.said).toEqual([
      'dialogs.deadlinePin.announce 3 dialogs.dayStartReview.reminders.untimedToday 1. dialogs.dayStartReview.carryOver.autoToday 1',
    ]);
  });

  it('says once, for all it wrote, how many of it wait', async () => {
    const slipped = {
      id: 't9',
      list_id: 'l1',
      deadline_date: '2026-10-30',
      scheduled_date: '2026-10-17',
    };
    h.store.push(slipped);
    h.plan = { todayRows: [slipped], todayTargets: [slipped] };
    h.saveAs = (task) =>
      (task.id === 't2' ? task : { ...task, pending: 'not_sent' }) as Row;
    render(<DayStartReviewChecker />);
    await settle();
    for (let write = 0; write < 4; write += 1) await answer();
    await settle();
    expect(h.said).toEqual([
      'dialogs.deadlinePin.announce 3 dialogs.dayStartReview.carryOver.autoToday 1 ' +
        'pendingChanges.saved.many 3',
    ]);
  });

  it('hands the review it opens the whole sentence, and marks its day before the carry-over', async () => {
    const slipped = {
      id: 't9',
      list_id: 'l1',
      deadline_date: '2026-10-30',
      scheduled_date: '2026-10-17',
    };
    h.store.push(slipped);
    h.plan = {
      todayRows: [slipped],
      todayTargets: [slipped],
      reminders: { untimed: [slipped], dueToday: [], countdown: [] },
      surfaced: 1,
    };
    render(<DayStartReviewChecker />);
    await settle();
    await answer();
    await answer();
    await answer();
    // The carry-over writes now: the review's day is already marked, so a
    // pass cut short here never writes and says the carry-over again.
    expect(ids()).toEqual(['t1', 't2', 't3', 't9']);
    expect(h.fired).toEqual(['deadlinePin', 'dayStartReview']);
    await answer();
    // Said by the review with its own first announcement.
    expect(h.said).toEqual([]);
    expect(h.dialog.openDayStartReview).toHaveBeenCalledWith(
      'dialogs.deadlinePin.announce 3 dialogs.dayStartReview.reminders.untimedToday 1. dialogs.dayStartReview.carryOver.autoToday 1',
    );
  });

  it('runs as the day it began on when its writes run past midnight', async () => {
    const slipped = {
      id: 't9',
      list_id: 'l1',
      deadline_date: '2026-10-30',
      scheduled_date: '2026-10-17',
    };
    h.store.push(slipped);
    h.plan = { todayRows: [slipped], todayTargets: [slipped] };
    render(<DayStartReviewChecker />);
    await settle();
    await answer();
    // Midnight passes while the pin writes.
    h.clock = '2026-10-19';
    for (let i = 0; i < 3; i += 1) await answer();
    expect(h.sent.map((task) => [task.id, task.scheduled_date])).toEqual([
      ['t1', '2026-10-18'],
      ['t2', '2026-10-18'],
      ['t3', '2026-10-18'],
      ['t9', '2026-10-18'],
    ]);
    // Its plans too: the pin's targets, the review, and what an undo leaves.
    expect(h.days).toEqual(['targets 2026-10-18', 'plan 2026-10-18', 'targets 2026-10-18']);
    // And its markers: the next day's pass follows once it is due.
    expect(h.firedOn).toEqual({ deadlinePin: '2026-10-18', dayStartReview: '2026-10-18' });
  });

  it("waits for the app's day where it lags the clock", async () => {
    // Woken after midnight: the hook still names the day before.
    h.clock = '2026-10-19';
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(h.sent).toEqual([]);
    expect(h.fired).toEqual([]);
    h.hookDay = '2026-10-19';
    view.rerender(<DayStartReviewChecker />);
    await settle();
    expect(ids()).toEqual(['t1']);
    expect(h.sent[0].scheduled_date).toBe('2026-10-19');
    expect(h.days[0]).toBe('targets 2026-10-19');
  });

  it("runs the next day's pass in the same window, its review opening again", async () => {
    h.plan = { surfaced: 1 };
    const view = render(<DayStartReviewChecker />);
    await settle();
    await answer();
    // Midnight passes while the pin writes: the review opens for day 18.
    h.clock = '2026-10-19';
    await answer();
    await answer();
    expect(h.dialog.openDayStartReview).toHaveBeenCalledTimes(1);
    h.dialog.mode = { kind: 'dayStartReview' };
    view.rerender(<DayStartReviewChecker />);
    h.dialog.mode = { kind: 'none' };
    view.rerender(<DayStartReviewChecker />);
    await settle();
    // The app's day catches up: day 19's pass pins, plans and opens its review.
    h.hookDay = '2026-10-19';
    view.rerender(<DayStartReviewChecker />);
    await settle();
    for (let i = 0; i < 3; i += 1) await answer();
    expect(h.days).toEqual([
      'targets 2026-10-18',
      'plan 2026-10-18',
      'targets 2026-10-19',
      'plan 2026-10-19',
    ]);
    expect(h.dialog.openDayStartReview).toHaveBeenCalledTimes(2);
  });

  it('plans from a pinned task under the id its write came back with', async () => {
    // Exchange gives a task a new id on every save.
    h.saveAs = (task) => ({ ...task, id: `${task.id}-v2` });
    render(<DayStartReviewChecker />);
    await settle();
    await answer();
    await answer();
    await answer();
    expect(h.plannedFrom?.map((task) => [task.id, task.scheduled_date])).toEqual([
      ['t1-v2', '2026-10-18'],
      ['t2-v2', '2026-10-18'],
      ['t3-v2', '2026-10-18'],
    ]);
  });

  it("marks the review's day only once the pin is done", async () => {
    render(<DayStartReviewChecker />);
    await settle();
    // A pass cut short now leaves the review to the next start.
    expect(h.fired).toEqual(['deadlinePin']);
    await answer();
    await answer();
    await answer();
    expect(h.fired).toEqual(['deadlinePin', 'dayStartReview']);
  });

  it('starts no second pass while one runs', async () => {
    const view = render(<DayStartReviewChecker />);
    await settle();
    // The tasks change while the pin writes (each landed write reads them
    // again): the review is still due, but the pass already runs.
    h.targets = h.fresh();
    view.rerender(<DayStartReviewChecker />);
    await settle();
    expect(h.plannedFrom).toBeNull();
    expect(ids()).toEqual(['t1']);
  });

  it('leaves a task alone that a dialog opened while its read was out', async () => {
    h.holdReads = true;
    const view = render(<DayStartReviewChecker />);
    await settle();
    // t1's read is out; the user opens t1 meanwhile.
    h.dialog.mode = { kind: 'task', task: h.store[0] };
    h.dialog.frames = [h.dialog.mode];
    view.rerender(<DayStartReviewChecker />);
    await act(async () => {
      h.releases.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await act(async () => {
      h.releases.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(ids()).toEqual(['t2']);
  });

  it('pins while the review is snoozed, and says so alone', async () => {
    h.snoozed = true;
    render(<DayStartReviewChecker />);
    await settle();
    await answer();
    await answer();
    await answer();
    expect(h.plannedFrom).toBeNull();
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 3']);
  });

  it("keeps the review's day while it is snoozed, and runs it once the snooze lifts", async () => {
    h.snoozed = true;
    const view = render(<DayStartReviewChecker />);
    await settle();
    await answer();
    await answer();
    await answer();
    expect(h.fired).toEqual(['deadlinePin']);
    h.snoozed = false;
    h.targets = h.fresh();
    view.rerender(<DayStartReviewChecker />);
    await settle();
    expect(h.plannedFrom).not.toBeNull();
    expect(h.fired).toEqual(['deadlinePin', 'dayStartReview']);
  });
});
