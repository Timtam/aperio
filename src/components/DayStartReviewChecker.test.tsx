import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';

import { refusedBesideMayStand } from '@aperio/shared';

import i18n from '../i18n';

/**
 * The review a silent carry-over batch opens once it is done: not on top of a
 * dialog that opened while the batch ran — a write's wait, a sync prompt —,
 * but once that dialog is closed.
 */

const {
  announced,
  dialog,
  gate,
  local,
  pinned,
  planned,
  gated,
  invokeMock,
  lists,
  store,
  toast,
  users,
} = vi.hoisted(() => {
  const gate = { release: () => {} };
  const gated = () =>
    new Promise((resolve) => {
      gate.release = () => resolve({});
    });
  type Row = { id: string; list_id: string; scheduled_date: string; title?: string };
  type Frame = {
    kind: string;
    task?: { id: string; list_id: string };
    target?: { kind: string; task?: { id: string; list_id: string } };
  };
  return {
    announced: [] as string[],
    dialog: {
      mode: { kind: 'none' } as Frame,
      frames: undefined as Frame[] | undefined,
      openDayStartReview: vi.fn(),
      invalidateData: vi.fn(),
    },
    gate,
    gated,
    invokeMock: { fn: gated as (cmd: string, args: unknown) => Promise<unknown> },
    // Local tasks, which a read finds by their id alone (`getTaskById`),
    // whichever list they are in now.
    local: { tasks: [] as Row[] },
    // What the pin would write: none, unless a test names them (then the
    // carry-over's undo leaves them on today).
    pinned: { targets: [] as Row[] },
    planned: {
      surfaced: 1,
      // The slipped rows: the first target unless a test names them.
      roots: null as Row[] | null,
      todayTargets: [{ id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' }] as {
        id: string;
        list_id: string;
        scheduled_date: string;
      }[],
      // The backlog batch's rows, each its own root: none unless a test names
      // them.
      backlogTargets: [] as Row[],
    },
    lists: new Map([
      ['l1', { id: 'l1', account_id: 'a' }],
      ['l2', { id: 'l2', account_id: 'b' }],
      // A second list on l1's account.
      ['l3', { id: 'l3', account_id: 'a' }],
    ]),
    // The store's tasks: the planned copies unless a test says otherwise.
    store: { tasks: null as Row[] | null },
    toast: {
      last: null as null | {
        message: string;
        undo?: { action: () => Promise<void> | void };
      },
      // Every toast shown, in order.
      all: [] as { message: string; undo?: { action: () => Promise<void> | void } }[],
    },
    // Every list's user is known, so the checker plans.
    users: { l1: null, l2: null, l3: null },
  };
  });

// `update_task` answers with the task as saved, as the host does: a test
// answering `{}` gets the copy it was sent.
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: unknown) =>
    invokeMock.fn(cmd, args).then((answer) =>
      cmd === 'update_task' && answer != null && !(answer as { id?: string }).id
        ? (args as { task: unknown }).task
        : answer,
    ),
}));
// A fresh read (`readTaskNow`) finds a local task by its id, any other in the
// store's copy of its list.
vi.mock('../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api/client')>()),
  getTaskById: (id: string) =>
    Promise.resolve(local.tasks.find((task) => task.id === id) ?? null),
  getTasks: (listId: string) =>
    Promise.resolve(
      (store.tasks ?? [...planned.todayTargets, ...planned.backlogTargets]).filter(
        (task) => task.list_id === listId,
      ),
    ),
}));
vi.mock('@aperio/shared', async () => ({
  ...(await vi.importActual<typeof import('@aperio/shared')>('@aperio/shared')),
  filterDeadlinePinTargets: () => pinned.targets,
  planDayStart: () => ({
    todayRows: planned.roots ?? [planned.todayTargets[0]],
    backlogRows: planned.backlogTargets,
    todayTargets: planned.todayTargets,
    backlogTargets: planned.backlogTargets,
    reminders: { untimed: [], dueToday: [], countdown: [] },
    surfaced: planned.surfaced,
  }),
}));
vi.mock('../intl/taskDay', () => ({ todayIsoKey: () => '2026-10-18' }));
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({
    tasks: store.tasks ?? [...planned.todayTargets, ...planned.backlogTargets],
    loading: false,
    taskListById: lists,
  }),
}));
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => users }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => dialog }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => announced.push(message),
}));
vi.mock('../state/toastContext', () => ({
  useToast: () => ({
    showToast: (input: NonNullable<(typeof toast)['last']>) => {
      toast.last = input;
      toast.all.push(input);
      return '';
    },
  }),
}));
vi.mock('../state/notify', () => ({ notify: () => Promise.resolve() }));
vi.mock('./dayStartReview', () => ({ isDayStartReviewSnoozed: () => false }));
vi.mock('../hooks/useCurrentDayKey', () => ({
  readFiredDayKey: () => null,
  shouldFireToday: (_trigger: unknown, fired: string | null, today: string) => fired !== today,
  useCurrentDayKey: () => '2026-10-18',
  writeFiredDayKey: () => {},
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
import { Facts, coreError, rejected, rejectionOf } from '../testing/coreErrors';

// A failed batch goes to the log only (`console.warn`), as before.
const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});

afterEach(() => {
  warn.mockClear();
  announced.length = 0;
  store.tasks = null;
  dialog.frames = undefined;
  dialog.mode = { kind: 'none' };
  dialog.openDayStartReview.mockClear();
  dialog.invalidateData.mockClear();
  invokeMock.fn = gated;
  planned.todayTargets = [{ id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' }];
  planned.backlogTargets = [];
  planned.roots = null;
  pinned.targets = [];
  local.tasks = [];
  toast.last = null;
  toast.all = [];
});

/** Let every read and write in flight move on. */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

describe('the review after a silent carry-over', () => {
  it('opens once the batch is done when no dialog is open', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).toHaveBeenCalledTimes(1);
  });

  it('hands the review its sentence, for the review to say with its own', async () => {
    render(<DayStartReviewChecker />);
    await settle();
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).toHaveBeenCalledWith(
      i18n.t('dialogs.dayStartReview.carryOver.autoToday', { count: 1 }),
    );
    expect(announced).toEqual([]);
  });

  it('waits for a dialog that opened while the batch ran', async () => {
    const view = render(<DayStartReviewChecker />);
    await settle();
    // A write's wait opens while the batch runs.
    dialog.mode = { kind: 'stepWrite' };
    view.rerender(<DayStartReviewChecker />);
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
    // The review cannot take the sentence: the pass says it now.
    expect(announced).toEqual([
      i18n.t('dialogs.dayStartReview.carryOver.autoToday', { count: 1 }),
    ]);
    // It closes: now the review opens, once.
    dialog.mode = { kind: 'none' };
    view.rerender(<DayStartReviewChecker />);
    expect(dialog.openDayStartReview).toHaveBeenCalledTimes(1);
    expect(dialog.openDayStartReview).toHaveBeenCalledWith();
    view.rerender(<DayStartReviewChecker />);
    expect(dialog.openDayStartReview).toHaveBeenCalledTimes(1);
  });

  it('opens none of its own when a click on its notification opened it meanwhile', async () => {
    const view = render(<DayStartReviewChecker />);
    // The day-start notification is clicked while the batch writes (TODO A5);
    // the user reads the review and closes it before the batch is done.
    dialog.mode = { kind: 'dayStartReview' };
    view.rerender(<DayStartReviewChecker />);
    dialog.mode = { kind: 'none' };
    view.rerender(<DayStartReviewChecker />);
    await settle();
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
    // The review it would have handed its sentence to was read already: the
    // pass says it itself.
    expect(announced).toEqual([
      i18n.t('dialogs.dayStartReview.carryOver.autoToday', { count: 1 }),
    ]);
  });

  it('nor a second one after the review it ends under is closed', async () => {
    const view = render(<DayStartReviewChecker />);
    dialog.mode = { kind: 'dayStartReview' };
    view.rerender(<DayStartReviewChecker />);
    await settle();
    await act(async () => {
      gate.release();
    });
    dialog.mode = { kind: 'none' };
    view.rerender(<DayStartReviewChecker />);
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
  });
});

/**
 * The silent batch writes its tasks one after the other, as the phone does:
 * side by side, a long batch sets off the provider's throttling by itself.
 */
describe('the silent carry-over batch', () => {
  /** Hold every write until the test answers it, a refusal when given. */
  function held() {
    const sent: string[] = [];
    const answers: ((err?: unknown) => void)[] = [];
    invokeMock.fn = (cmd, args) => {
      if (cmd !== 'update_task') return Promise.resolve({});
      sent.push((args as { task: { id: string } }).task.id);
      return new Promise((resolve, reject) =>
        answers.push((err) => (err === undefined ? resolve({}) : reject(err))),
      );
    };
    const answer = async (err?: unknown) => {
      await act(async () => {
        answers.shift()?.(err);
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
    };
    return { sent, answers, answer };
  }

  const started = settle;

  it('writes one task after the other', async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
    ];
    const { sent, answer } = held();
    render(<DayStartReviewChecker />);
    await started();
    expect(sent).toEqual(['t1']);
    await answer();
    expect(sent).toEqual(['t1', 't2']);
  });

  it('leaves what is refused to the list of the pending changes', async () => {
    planned.todayTargets = [{ id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' }];
    const saves: unknown[] = [];
    invokeMock.fn = (cmd, args) => {
      if (cmd === 'update_task') saves.push(args);
      return Promise.resolve({});
    };
    render(<DayStartReviewChecker />);
    await started();
    expect(saves).toEqual([expect.objectContaining({ mayWait: true, unattended: true })]);
  });

  it('lets the other tasks go after one is refused', async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
    ];
    const { sent, answer } = held();
    render(<DayStartReviewChecker />);
    await started();
    await answer({ code: 'not_found', message: 'gone' });
    expect(sent).toEqual(['t1', 't2']);
    await answer();
    // Not every task was carried: no undo offered, the rows read again.
    expect(toast.last).toBeNull();
    expect(dialog.invalidateData).toHaveBeenCalled();
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("goes on after a busy provider: what cannot go now is kept on this device", async () => {
    // t2 is in another list of t1's account, whose provider is busy.
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l3', scheduled_date: '2026-10-17' },
      { id: 't3', list_id: 'l2', scheduled_date: '2026-10-17' },
    ];
    const { sent, answers, answer } = held();
    render(<DayStartReviewChecker />);
    await started();
    await answer(coreError(Facts.busy()));
    expect(sent).toEqual(['t1', 't2']);
    await answer();
    await answer();
    expect(sent).toEqual(['t1', 't2', 't3']);
    expect(answers).toEqual([]);
  });

  it('leaves a task alone that a dialog opened meanwhile, and its undo too', async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
    ];
    const { sent, answer } = held();
    const view = render(<DayStartReviewChecker />);
    await started();
    dialog.mode = { kind: 'task', task: { id: 't2', list_id: 'l1' } };
    view.rerender(<DayStartReviewChecker />);
    await answer();
    expect(sent).toEqual(['t1']);
    // The undo takes back only what the batch wrote.
    dialog.mode = { kind: 'none' };
    view.rerender(<DayStartReviewChecker />);
    const undo = toast.last?.undo;
    expect(undo).toBeTruthy();
    const undone = Promise.resolve(undo!.action());
    await started();
    await answer();
    await undone;
    expect(sent).toEqual(['t1', 't1']);
  });

  it('sees an editor under a write\'s wait, and a task being moved', async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't3', list_id: 'l1', scheduled_date: '2026-10-17' },
    ];
    const { sent, answer } = held();
    const view = render(<DayStartReviewChecker />);
    await started();
    // t2's editor waits under a write's wait; t3 is in the move dialog.
    dialog.frames = [
      { kind: 'task', task: { id: 't2', list_id: 'l1' } },
      { kind: 'stepWrite' },
      { kind: 'moveCopy', target: { kind: 'task', task: { id: 't3', list_id: 'l1' } } },
    ];
    dialog.mode = dialog.frames[2];
    view.rerender(<DayStartReviewChecker />);
    await answer();
    expect(sent).toEqual(['t1']);
  });

  it('leaves a task alone that changed or went meanwhile, and counts the roots it wrote', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t2 = { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t3 = { id: 't3', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t4 = { id: 't4', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1, t2, t3, t4];
    planned.roots = [t1, t3, t4];
    const { sent, answer } = held();
    const view = render(<DayStartReviewChecker />);
    await started();
    // Meanwhile the user plans t3 for another day, t4 is deleted, and t2
    // gets a new title: t2 is written onto the store's copy.
    store.tasks = [
      t1,
      { ...t2, title: 'renamed' },
      { ...t3, scheduled_date: '2026-10-25' },
    ];
    view.rerender(<DayStartReviewChecker />);
    let body: unknown = null;
    invokeMock.fn = (_cmd, args) => {
      body = (args as { task: unknown }).task;
      sent.push((args as { task: { id: string } }).task.id);
      return Promise.resolve({});
    };
    await answer();
    expect(sent).toEqual(['t1', 't2']);
    expect(body).toMatchObject({ id: 't2', title: 'renamed', scheduled_date: '2026-10-18' });
    // One of the three roots was carried: the review it opens says so.
    const said = i18n.t('dialogs.dayStartReview.carryOver.autoToday', { count: 1 });
    expect(dialog.openDayStartReview).toHaveBeenCalledWith(said);
    expect(toast.last?.message).toBe(
      i18n.t('dialogs.dayStartReview.carryOver.autoTodayToast', { count: 1 }),
    );
  });

  it('carries a task due today to today with no row of its own, and counts it', async () => {
    // Its parent went to the backlog: the plan has no row for today, only
    // the task the pin could not write (`cal_core::day_start::plan`).
    const c = { id: 'c', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [c];
    planned.roots = [];
    const { sent, answer } = held();
    render(<DayStartReviewChecker />);
    await started();
    expect(sent).toEqual(['c']);
    await answer();
    // No row was carried: what moved is counted.
    expect(dialog.openDayStartReview).toHaveBeenCalledWith(
      i18n.t('dialogs.dayStartReview.carryOver.autoToday', { count: 1 }),
    );
  });

  it('shows its toasts once every batch is done', async () => {
    // One list carries to today, another to the backlog: two batches.
    planned.todayTargets = [{ id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' }];
    planned.backlogTargets = [{ id: 'b1', list_id: 'l2', scheduled_date: '2026-10-17' }];
    const { sent, answer } = held();
    render(<DayStartReviewChecker />);
    await started();
    await answer();
    // The backlog batch writes: no toast yet, so no undo beside it.
    expect(sent).toEqual(['t1', 'b1']);
    expect(toast.last).toBeNull();
    await answer();
    // Each batch's toast, in order, each with its undo.
    expect(toast.all.map((shown) => [shown.message, shown.undo != null])).toEqual([
      [i18n.t('dialogs.dayStartReview.carryOver.autoTodayToast', { count: 1 }), true],
      [i18n.t('dialogs.dayStartReview.carryOver.autoBacklogToast', { count: 1 }), true],
    ]);
    expect(dialog.openDayStartReview).toHaveBeenCalledWith(
      [
        i18n.t('dialogs.dayStartReview.carryOver.autoToday', { count: 1 }),
        i18n.t('dialogs.dayStartReview.carryOver.autoBacklog', { count: 1 }),
      ].join(' '),
    );
  });
});

/**
 * The carry-over's Undo, which writes every task back (decisions 273, 277):
 * one turned away after others landed leaves the undo partly saved, never
 * "nothing was changed", and the rows read again.
 */
describe('the undo of a silent carry-over', () => {
  it('lands in part when one write is turned away', async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
    ];
    // The carry lands; the undo of t2 meets a busy provider.
    invokeMock.fn = (_cmd, args) => {
      const task = (args as { task: { id: string; scheduled_date: string } }).task;
      return task.id === 't2' && task.scheduled_date === '2026-10-17'
        ? Promise.reject(coreError(Facts.busy()))
        : Promise.resolve({});
    };
    render(<DayStartReviewChecker />);
    await settle();
    const undo = toast.last?.undo;
    expect(undo).toBeTruthy();
    dialog.invalidateData.mockClear();
    expect(await rejectionOf(undo!.action())).toEqual(rejected(Facts.partlySaved('undo', Facts.busy())));
    expect(dialog.invalidateData).toHaveBeenCalled();
  });

  it('names a refused undo beside one whose answer was lost (TODO B14)', async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
    ];
    // The carry lands; the undo of t1 is turned down, the undo of t2's
    // answer is lost: t2 may be back, so never "nothing was changed".
    invokeMock.fn = (_cmd, args) => {
      const task = (args as { task: { id: string; scheduled_date: string } }).task;
      if (task.scheduled_date !== '2026-10-17') return Promise.resolve({});
      return Promise.reject(
        task.id === 't1'
          ? { code: 'forbidden', message: 'no access' }
          : { code: 'network', message: 'connection reset' },
      );
    };
    render(<DayStartReviewChecker />);
    await settle();
    const undo = toast.last?.undo;
    expect(undo).toBeTruthy();
    const failure = await Promise.resolve(undo!.action()).then(
      () => null,
      (err: unknown) => err,
    );
    expect(refusedBesideMayStand(failure)?.step).toBe('undo');
  });

  it('counts the rows it took back, not the ones the batch carried', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t2 = { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' };
    // d comes along below t1, its list coupling.
    const d = { id: 'd', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1, t2, d];
    planned.roots = [t1, t2];
    invokeMock.fn = () => Promise.resolve({});
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(toast.last?.message).toBe(
      i18n.t('dialogs.dayStartReview.carryOver.autoTodayToast', { count: 2 }),
    );
    // The user plans t2 for another day before undoing.
    store.tasks = [
      { ...t1, scheduled_date: '2026-10-18' },
      { ...t2, scheduled_date: '2026-10-25' },
      { ...d, scheduled_date: '2026-10-18' },
    ];
    view.rerender(<DayStartReviewChecker />);
    announced.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    // t1 and d went back: one row.
    expect(announced).toEqual([
      i18n.t('dialogs.dayStartReview.carryOver.undoAnnounce', { count: 1 }),
    ]);
  });

  it('reads each task back under the id its write came back with', async () => {
    // Exchange gives a task a new id on every save.
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1];
    const sent: { id: string; scheduled_date: string | null }[] = [];
    invokeMock.fn = (_cmd, args) => {
      const task = (args as { task: (typeof sent)[number] }).task;
      sent.push(task);
      return Promise.resolve({ ...task, id: `${task.id}-v2` });
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    store.tasks = [{ ...t1, id: 't1-v2', scheduled_date: '2026-10-18' }];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual([
      expect.objectContaining({ id: 't1-v2', scheduled_date: '2026-10-17' }),
    ]);
  });

  it('writes nothing for a task already on the day, and takes nothing back for it', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    // c comes along below t1, already planned for today.
    const c = { id: 'c', list_id: 'l1', scheduled_date: '2026-10-18' };
    planned.todayTargets = [t1, c];
    planned.roots = [t1];
    const sent: string[] = [];
    invokeMock.fn = (_cmd, args) => {
      sent.push((args as { task: { id: string } }).task.id);
      return Promise.resolve({});
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(sent).toEqual(['t1']);
    store.tasks = [{ ...t1, scheduled_date: '2026-10-18' }, c];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual(['t1']);
  });

  it('keeps a day the user set since, and writes back onto a fresh read', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t2 = { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1, t2];
    const sent: { id: string; scheduled_date: string | null; title?: string }[] = [];
    invokeMock.fn = (_cmd, args) => {
      sent.push((args as { task: (typeof sent)[number] }).task);
      return Promise.resolve({});
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(sent.map((task) => task.id)).toEqual(['t1', 't2']);
    // The store reads what the batch wrote; then the user renames t1 and
    // plans t2 for another day.
    store.tasks = [
      { ...t1, scheduled_date: '2026-10-18', title: 'renamed' },
      { ...t2, scheduled_date: '2026-10-25' },
    ];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual([
      expect.objectContaining({ id: 't1', scheduled_date: '2026-10-17', title: 'renamed' }),
    ]);
  });
  it('leaves a task due today on today, and counts the rows it took back', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    const c = { id: 'c', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1, c];
    planned.roots = [t1];
    // The pin could not write c; the carry-over put it on today instead.
    pinned.targets = [c];
    const sent: { id: string; scheduled_date: string | null }[] = [];
    let calls = 0;
    invokeMock.fn = (_cmd, args) => {
      sent.push((args as { task: (typeof sent)[number] }).task);
      return ++calls === 1
        ? Promise.reject({ code: 'network', message: 'offline' })
        : Promise.resolve({});
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(sent.map((task) => task.id)).toEqual(['c', 't1', 'c']);
    store.tasks = [
      { ...t1, scheduled_date: '2026-10-18' },
      { ...c, scheduled_date: '2026-10-18' },
    ];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    announced.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual([expect.objectContaining({ id: 't1', scheduled_date: '2026-10-17' })]);
    expect(announced).toEqual([
      i18n.t('dialogs.dayStartReview.carryOver.undoAnnounce', { count: 1 }),
    ]);
  });

  it('offers no undo when all it wrote stays on today', async () => {
    const c = { id: 'c', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [c];
    planned.roots = [];
    // The pin's write of c is lost; the carry-over puts it on today.
    pinned.targets = [c];
    let calls = 0;
    invokeMock.fn = () =>
      ++calls === 1
        ? Promise.reject({ code: 'network', message: 'offline' })
        : Promise.resolve({});
    render(<DayStartReviewChecker />);
    await settle();
    expect(toast.last?.message).toBe(
      i18n.t('dialogs.dayStartReview.carryOver.autoTodayToast', { count: 1 }),
    );
    expect(toast.last?.undo).toBeUndefined();
  });

  it('says so when every task has another day by the undo', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1];
    const sent: string[] = [];
    invokeMock.fn = (_cmd, args) => {
      sent.push((args as { task: { id: string } }).task.id);
      return Promise.resolve({});
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    store.tasks = [{ ...t1, scheduled_date: '2026-10-25' }];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    announced.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual([]);
    expect(announced).toEqual([i18n.t('dialogs.dayStartReview.carryOver.undoNothing')]);
  });

  it('leaves alone a task moved to another list or deleted since', async () => {
    // t1 is local: a read finds it by its id in whichever list it is now.
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t2 = { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1, t2];
    local.tasks = [t1];
    const sent: string[] = [];
    invokeMock.fn = (_cmd, args) => {
      sent.push((args as { task: { id: string } }).task.id);
      return Promise.resolve({});
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(sent).toEqual(['t1', 't2']);
    // The user moves t1 to l2, still on today, and deletes t2.
    local.tasks = [{ ...t1, list_id: 'l2', scheduled_date: '2026-10-18' }];
    store.tasks = [];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    announced.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual([]);
    expect(announced).toEqual([i18n.t('dialogs.dayStartReview.carryOver.undoNothing')]);
  });

  it('leaves alone a task whose deletion waits', async () => {
    // Its row shows the day it had at the provider: written, it would stay.
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1];
    const sent: string[] = [];
    invokeMock.fn = (_cmd, args) => {
      sent.push((args as { task: { id: string } }).task.id);
      return Promise.resolve({});
    };
    for (const pending of ['deleting', 'deletion_question']) {
      store.tasks = [t1];
      const view = render(<DayStartReviewChecker />);
      await settle();
      expect(sent).toEqual(['t1']);
      store.tasks = [{ ...t1, pending } as typeof t1];
      view.rerender(<DayStartReviewChecker />);
      sent.length = 0;
      await Promise.resolve(toast.last?.undo?.action());
      expect(sent).toEqual([]);
      view.unmount();
    }
  });

  it('names a refused undo as such where the other task was left alone', async () => {
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t2 = { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [t1, t2];
    // The carry lands; the undo of t2 is turned down.
    invokeMock.fn = (_cmd, args) => {
      const task = (args as { task: { id: string; scheduled_date: string } }).task;
      return task.id === 't2' && task.scheduled_date === '2026-10-17'
        ? Promise.reject({ code: 'forbidden', message: 'no access' })
        : Promise.resolve({});
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    // The user plans t1 for another day: the undo leaves it, and nothing
    // of it landed, so the refusal is not "partly saved".
    store.tasks = [
      { ...t1, scheduled_date: '2026-10-25' },
      { ...t2, scheduled_date: '2026-10-18' },
    ];
    view.rerender(<DayStartReviewChecker />);
    await expect(Promise.resolve(toast.last?.undo?.action())).rejects.toEqual({
      code: 'forbidden',
      message: 'no access',
    });
  });

  it('reads each task back under its own new id, past one it leaves on today', async () => {
    // c is due today; the pin could not write it, and the carry-over put it
    // on today first. Exchange gives each a new id on every save.
    const c = { id: 'c', list_id: 'l1', scheduled_date: '2026-10-17' };
    const t1 = { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' };
    planned.todayTargets = [c, t1];
    planned.roots = [c, t1];
    pinned.targets = [c];
    const sent: { id: string; scheduled_date: string | null }[] = [];
    let calls = 0;
    invokeMock.fn = (_cmd, args) => {
      const task = (args as { task: (typeof sent)[number] }).task;
      sent.push(task);
      return ++calls === 1
        ? Promise.reject({ code: 'network', message: 'offline' })
        : Promise.resolve({ ...task, id: `${task.id}-v2` });
    };
    const view = render(<DayStartReviewChecker />);
    await settle();
    expect(sent.map((task) => task.id)).toEqual(['c', 'c', 't1']);
    store.tasks = [
      { ...c, id: 'c-v2', scheduled_date: '2026-10-18' },
      { ...t1, id: 't1-v2', scheduled_date: '2026-10-18' },
    ];
    view.rerender(<DayStartReviewChecker />);
    sent.length = 0;
    await Promise.resolve(toast.last?.undo?.action());
    expect(sent).toEqual([
      expect.objectContaining({ id: 't1-v2', scheduled_date: '2026-10-17' }),
    ]);
  });
});
