import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';

/**
 * The silent deadline pin writes its tasks one after the other, as the phone
 * does (`runDeadlinePin` in mobile/src/state/useDayStartChecks.ts): side by
 * side, many pinned tasks set off the provider's throttling by themselves. A
 * refused task lets the others go, a busy provider holds back the rest of its
 * account, and each write reads the task as it is by then: left alone while a
 * dialog has it open, else the store's copy.
 */

type Row = {
  id: string;
  list_id: string;
  title?: string;
  deadline_date: string;
  scheduled_date: string | null;
};

const BUSY = { code: 'forbidden', message: 'provider-busy: http-429' };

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
    store: fresh(),
    lists: new Map([
      ['l1', { id: 'l1', account_id: 'a' }],
      ['l2', { id: 'l2', account_id: 'b' }],
    ]),
    dialog: {
      mode: { kind: 'none' } as { kind: string; task?: Row },
      frames: undefined as { kind: string; task?: Row }[] | undefined,
      invalidateData: vi.fn(),
    },
    said: [] as string[],
  };
});

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: { task: Row }) => {
    if (cmd !== 'update_task') return Promise.resolve(null);
    h.sent.push(args.task);
    return new Promise((resolve, reject) =>
      h.answers.push((err) => (err === undefined ? resolve({}) : reject(err))),
    );
  },
}));
vi.mock('@aperio/shared', async () => ({
  ...(await vi.importActual<typeof import('@aperio/shared')>('@aperio/shared')),
  filterDeadlinePinTargets: () => h.targets,
}));
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, values?: { count?: number }) => `${key} ${values?.count ?? ''}`.trim(),
  }),
}));
vi.mock('../intl/taskDay', () => ({ todayIsoKey: () => '2026-10-18' }));
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({ tasks: h.store, loading: false, taskListById: h.lists }),
}));
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => ({ l1: null, l2: null }) }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => h.dialog }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => h.said.push(message),
}));
vi.mock('../hooks/useCurrentDayKey', () => ({
  readFiredDayKey: () => null,
  shouldFireToday: (_trigger: unknown, fired: string | null, today: string) => fired !== today,
  useCurrentDayKey: () => '2026-10-18',
  writeFiredDayKey: () => {},
}));
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ dayStartTrigger: 'immediate', hydrating: false }),
}));

import { DeadlinePinChecker } from './DeadlinePinChecker';

// A failed batch goes to the log only (`console.warn`), as before.
const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});

afterEach(() => {
  warn.mockClear();
  h.sent.length = 0;
  h.answers.length = 0;
  h.targets = h.fresh();
  h.store = h.fresh();
  h.dialog.mode = { kind: 'none' };
  h.dialog.frames = undefined;
  h.dialog.invalidateData.mockClear();
  h.said.length = 0;
});

/** Answer the write in flight (a refusal when `err` is given) and let the
 *  batch send its next one. */
async function answer(err?: unknown) {
  await act(async () => {
    h.answers.shift()?.(err);
    await Promise.resolve();
  });
}

async function started() {
  await act(async () => {
    await Promise.resolve();
  });
}

const ids = () => h.sent.map((task) => task.id);

describe('the silent deadline pin', () => {
  it('writes one task after the other', async () => {
    render(<DeadlinePinChecker />);
    await started();
    expect(ids()).toEqual(['t1']);
    for (const next of [['t1', 't2'], ['t1', 't2', 't3']]) {
      await answer();
      expect(ids()).toEqual(next);
    }
    await answer();
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 3']);
    expect(h.dialog.invalidateData).toHaveBeenCalled();
  });

  it('lets the other tasks go after one is refused', async () => {
    render(<DeadlinePinChecker />);
    await started();
    await answer({ code: 'not_found', message: 'gone' });
    await answer();
    await answer();
    expect(ids()).toEqual(['t1', 't2', 't3']);
    // Not every task was pinned: nothing said, the rows read again.
    expect(h.said).toEqual([]);
    expect(h.dialog.invalidateData).toHaveBeenCalled();
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("holds back the rest of a busy provider's account, never another account's", async () => {
    render(<DeadlinePinChecker />);
    await started();
    await answer(BUSY);
    expect(ids()).toEqual(['t1', 't3']);
    await answer();
    expect(h.answers).toEqual([]);
    expect(h.said).toEqual([]);
  });

  it('leaves a task alone that a dialog opened meanwhile', async () => {
    const view = render(<DeadlinePinChecker />);
    await started();
    h.dialog.mode = { kind: 'task', task: h.store[1] };
    view.rerender(<DeadlinePinChecker />);
    await answer();
    expect(ids()).toEqual(['t1', 't3']);
    await answer();
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 2']);
  });

  it("sees an editor under a write's wait", async () => {
    const view = render(<DeadlinePinChecker />);
    await started();
    h.dialog.frames = [{ kind: 'task', task: h.store[1] }, { kind: 'stepWrite' }];
    h.dialog.mode = h.dialog.frames[1];
    view.rerender(<DeadlinePinChecker />);
    await answer();
    expect(ids()).toEqual(['t1', 't3']);
  });

  it('leaves a task alone that the user planned meanwhile, and counts what it wrote', async () => {
    const view = render(<DeadlinePinChecker />);
    await started();
    h.store = h.store.map((task) =>
      task.id === 't2' ? { ...task, scheduled_date: '2026-10-20' } : task,
    );
    view.rerender(<DeadlinePinChecker />);
    await answer();
    expect(ids()).toEqual(['t1', 't3']);
    await answer();
    expect(h.said).toEqual(['dialogs.deadlinePin.announce 2']);
  });

  it('writes the copy the store has by then', async () => {
    const view = render(<DeadlinePinChecker />);
    await started();
    // The user renames t2 while t1 is on its way.
    h.store = h.store.map((task) => (task.id === 't2' ? { ...task, title: 'renamed' } : task));
    view.rerender(<DeadlinePinChecker />);
    await answer();
    expect(h.sent[1]).toMatchObject({ id: 't2', title: 'renamed', scheduled_date: '2026-10-18' });
  });
});
