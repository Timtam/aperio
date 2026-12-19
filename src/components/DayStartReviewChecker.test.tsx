import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';

import { refusedBesideMayStand } from '@aperio/shared';

/**
 * The review a silent carry-over batch opens once it is done: not on top of a
 * dialog that opened while the batch ran — a write's wait, a sync prompt —,
 * but once that dialog is closed.
 */

const { dialog, gate, planned, gated, invokeMock, lists, toast } = vi.hoisted(() => {
  const gate = { release: () => {} };
  const gated = () =>
    new Promise((resolve) => {
      gate.release = () => resolve({});
    });
  return {
    dialog: {
      mode: { kind: 'none' } as { kind: string; task?: { id: string; list_id: string } },
      openDayStartReview: vi.fn(),
      invalidateData: vi.fn(),
    },
    gate,
    gated,
    invokeMock: { fn: gated as (cmd: string, args: unknown) => Promise<unknown> },
    planned: {
      surfaced: 1,
      todayTargets: [{ id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' }] as {
        id: string;
        list_id: string;
        scheduled_date: string;
      }[],
    },
    lists: new Map([
      ['l1', { id: 'l1', account_id: 'a' }],
      ['l2', { id: 'l2', account_id: 'b' }],
    ]),
    toast: { last: null as null | { undo?: { action: () => Promise<void> | void } } },
  };
});

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: unknown) => invokeMock.fn(cmd, args),
}));
vi.mock('@aperio/shared', async () => ({
  ...(await vi.importActual<typeof import('@aperio/shared')>('@aperio/shared')),
  planDayStart: () => ({
    todayRows: [{ id: 't1' }],
    backlogRows: [],
    todayTargets: planned.todayTargets,
    backlogTargets: [],
    reminders: { untimed: [], dueToday: [], countdown: [] },
    surfaced: planned.surfaced,
  }),
}));
vi.mock('../intl/taskDay', () => ({ todayIsoKey: () => '2026-10-18' }));
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({ tasks: [], loading: false, taskListById: lists }),
}));
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => ({}) }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => dialog }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/toastContext', () => ({
  useToast: () => ({
    showToast: (input: (typeof toast)['last']) => {
      toast.last = input;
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

// A failed batch goes to the log only (`console.warn`), as before.
const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});

afterEach(() => {
  warn.mockClear();
  dialog.mode = { kind: 'none' };
  dialog.openDayStartReview.mockClear();
  dialog.invalidateData.mockClear();
  invokeMock.fn = gated;
  planned.todayTargets = [{ id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' }];
  toast.last = null;
});

describe('the review after a silent carry-over', () => {
  it('opens once the batch is done when no dialog is open', async () => {
    render(<DayStartReviewChecker />);
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).toHaveBeenCalledTimes(1);
  });

  it('waits for a dialog that opened while the batch ran', async () => {
    const view = render(<DayStartReviewChecker />);
    // A write's wait opens while the batch runs.
    dialog.mode = { kind: 'stepWrite' };
    view.rerender(<DayStartReviewChecker />);
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
    // It closes: now the review opens, once.
    dialog.mode = { kind: 'none' };
    view.rerender(<DayStartReviewChecker />);
    expect(dialog.openDayStartReview).toHaveBeenCalledTimes(1);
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
    await act(async () => {
      gate.release();
    });
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
  });

  it('nor a second one after the review it ends under is closed', async () => {
    const view = render(<DayStartReviewChecker />);
    dialog.mode = { kind: 'dayStartReview' };
    view.rerender(<DayStartReviewChecker />);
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
        await Promise.resolve();
      });
    };
    return { sent, answers, answer };
  }

  async function started() {
    await act(async () => {
      await Promise.resolve();
    });
  }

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

  it("holds back the rest of a busy provider's account, never another account's", async () => {
    planned.todayTargets = [
      { id: 't1', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't2', list_id: 'l1', scheduled_date: '2026-10-17' },
      { id: 't3', list_id: 'l2', scheduled_date: '2026-10-17' },
    ];
    const { sent, answers, answer } = held();
    render(<DayStartReviewChecker />);
    await started();
    await answer({ code: 'forbidden', message: 'provider-busy: http-429' });
    expect(sent).toEqual(['t1', 't3']);
    await answer();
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
    await answer();
    await undone;
    expect(sent).toEqual(['t1', 't1']);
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
        ? Promise.reject({ code: 'forbidden', message: 'provider-busy: http-429' })
        : Promise.resolve({});
    };
    render(<DayStartReviewChecker />);
    await act(async () => {
      await Promise.resolve();
    });
    const undo = toast.last?.undo;
    expect(undo).toBeTruthy();
    dialog.invalidateData.mockClear();
    await expect(Promise.resolve(undo!.action())).rejects.toEqual({
      code: 'network',
      message: 'partly-saved: undo',
    });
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
    await act(async () => {
      await Promise.resolve();
    });
    const undo = toast.last?.undo;
    expect(undo).toBeTruthy();
    const failure = await Promise.resolve(undo!.action()).then(
      () => null,
      (err: unknown) => err,
    );
    expect(refusedBesideMayStand(failure)?.step).toBe('undo');
  });
});
