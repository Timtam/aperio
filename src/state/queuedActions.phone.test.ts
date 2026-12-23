// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { coreError, Facts } from '../testing/coreErrors';

/**
 * What becomes of a request made elsewhere — a check-off on the home screen's
 * widget, an event or a task asked of Siri — that cannot be carried out: it is
 * never dropped without a word (`mobile/src/state/queuedActions.ts`,
 * `requestNotice.ts`). Run here because the phone has no test runner; loaded
 * through a path the type checker does not follow.
 */
const QUEUE_MODULE = '../../mobile/src/state/queuedActions';
const NOTICE_MODULE = '../../mobile/src/state/requestNotice';

const store = vi.hoisted(() => new Map<string, string>());
const storage = vi.hoisted(() => () => ({
  default: {
    getItem: async (key: string) => store.get(key) ?? null,
    setItem: async (key: string, value: string) => {
      if (phone.full) throw new Error('no space left');
      store.set(key, value);
    },
  },
}));
const phone = vi.hoisted(() => ({
  full: false,
  pending: [] as Record<string, unknown>[],
  cleared: [] as string[],
  alerts: [] as string[],
  canShow: null as Promise<void> | null,
  createEvent: vi.fn(),
  createTask: vi.fn(),
  getTasks: vi.fn(),
  listCalendars: vi.fn(),
  listTaskLists: vi.fn(),
  applyTaskToggle: vi.fn(),
}));
vi.mock('react-native', () => ({
  Alert: { alert: (title: string, text: string) => phone.alerts.push(`${title} | ${text}`) },
}));
vi.mock('@react-native-async-storage/async-storage', storage);
vi.mock('../../mobile/node_modules/@react-native-async-storage/async-storage', storage);
vi.mock('../../mobile/i18n', () => ({
  default: {
    t: (key: string, values?: { title?: string }) =>
      values?.title ? `${key}(${values.title})` : key,
  },
}));
vi.mock('../../mobile/modules/cal-ffi', () => ({
  default: {
    pendingWidgetActionsJson: async () => JSON.stringify(phone.pending),
    clearWidgetAction: async (id: string) => {
      phone.cleared.push(id);
      phone.pending = phone.pending.filter((one) => one.id !== id);
    },
  },
}));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));
vi.mock('../../mobile/src/api/calendar', () => ({
  listCalendars: phone.listCalendars,
  createEvent: phone.createEvent,
}));
vi.mock('../../mobile/src/api/client', () => ({
  createTask: phone.createTask,
  getTasks: phone.getTasks,
  listTaskLists: phone.listTaskLists,
}));
vi.mock('../../mobile/src/state/lastUsedCalendar', () => ({
  readLastUsedCalendar: async () => null,
}));
vi.mock('../../mobile/src/state/lastUsedTaskList', () => ({
  readLastUsedTaskList: async () => null,
}));
vi.mock('../../mobile/src/state/whenAlertCanShow', () => ({
  whenAlertCanShow: async () => phone.canShow ?? undefined,
}));
vi.mock('../../mobile/src/state/taskToggle', () => ({
  applyTaskToggle: phone.applyTaskToggle,
}));

interface Queue {
  drainQueuedActions(): Promise<boolean>;
  retryWaitingRequests(): void;
}
interface Notice {
  showRequestNotices(): Promise<void>;
}
const queue = async () => (await import(/* @vite-ignore */ QUEUE_MODULE)) as Queue;
const drain = async () => (await queue()).drainQueuedActions();
/** You open the app. */
const opened = async () => {
  (await queue()).retryWaitingRequests();
  return drain();
};
/** Aperio was started anew: the notices know only what was stored. */
const started = async () =>
  ((await import(/* @vite-ignore */ `${NOTICE_MODULE}?restarted`)) as Notice).showRequestNotices();
/** What an alert showed, once all that was started is through. */
const told = async () => {
  await new Promise((resolve) => setTimeout(resolve, 0));
  return phone.alerts.splice(0);
};

const event = { id: 'e', version: 1, action: 'createEvent', title: 'Zahnarzt', startsAt: '2026-12-15T10:00:00.000Z' };
const task = { id: 't', version: 1, action: 'createTask', title: 'Milch' };
const tap = { id: 'w', version: 1, action: 'toggle', itemId: 'task-1', containerId: 'list-1' };

const said = (what: string, how: string, title: string) =>
  `mobile.spoken.title | mobile.spoken.${what}.${how}(${title})`;

beforeEach(async () => {
  (await queue()).retryWaitingRequests();
  phone.listCalendars.mockResolvedValue([
    { id: 'cal', name: 'cal', read_only: false, time_zones: 'all' },
  ]);
  phone.listTaskLists.mockResolvedValue([{ id: 'list-1', name: 'list' }]);
  phone.getTasks.mockResolvedValue([{ id: 'task-1', list_id: 'list-1', status: 'open' }]);
  phone.createEvent.mockResolvedValue({});
  phone.createTask.mockResolvedValue({});
  phone.applyTaskToggle.mockResolvedValue({ status: 'completed', saved: [] });
});
afterEach(() => {
  phone.pending = [];
  phone.cleared = [];
  store.clear();
  phone.alerts = [];
  phone.canShow = null;
  phone.full = false;
  vi.clearAllMocks();
});

describe('a spoken request that cannot be carried out', () => {
  it('stays while nothing of it went out, and that is said once', async () => {
    for (const failure of [Facts.unreached('no route'), Facts.busy(), Facts.plain('auth')]) {
      phone.pending = [event];
      phone.createEvent.mockRejectedValue(coreError(failure));
      await drain();
      expect([failure.class, ...phone.cleared]).toEqual([failure.class]);
      expect(await told()).toEqual([said('event', 'later', 'Zahnarzt')]);
      await opened();
      expect(phone.createEvent).toHaveBeenCalledTimes(2);
      expect(await told()).toEqual([]);

      phone.createEvent.mockClear().mockResolvedValue({});
      expect(await opened()).toBe(true);
      expect(phone.cleared).toEqual(['e']);
      phone.cleared = [];
      phone.createEvent.mockClear();
    }
  });

  it('is over where it may stand or was turned away, and says which', async () => {
    const outcomes = [
      [Facts.plain('network', 'timed out'), 'unsure'],
      [Facts.plain('forbidden', 'read only'), 'failed'],
    ] as const;
    for (const [failure, how] of outcomes) {
      phone.pending = [task];
      phone.createTask.mockRejectedValue(coreError(failure));
      await drain();
      expect(phone.cleared).toEqual(['t']);
      expect(await told()).toEqual([said('task', how, 'Milch')]);
      phone.cleared = [];
    }
  });

  it('says that there is nothing it could go to', async () => {
    phone.pending = [event, task];
    phone.listCalendars.mockResolvedValue([{ id: 'feed', read_only: true }]);
    phone.listTaskLists.mockResolvedValue([]);
    await drain();
    expect(phone.cleared).toEqual(['e', 't']);
    const shown = (await told()).join();
    expect(shown).toContain('mobile.spoken.event.nowhere(Zahnarzt)');
    expect(shown).toContain('mobile.spoken.task.nowhere(Milch)');
  });

  it('stays where the calendars could not be read, without a word', async () => {
    phone.pending = [event];
    phone.listCalendars.mockRejectedValueOnce(new Error('internal: locked'));
    await drain();
    expect(phone.cleared).toEqual([]);
    expect(await told()).toEqual([]);
  });

  it('is said after a restart where no alert could show it before', async () => {
    phone.pending = [task];
    phone.createTask.mockRejectedValue(coreError(Facts.plain('forbidden', 'read only')));
    phone.canShow = new Promise(() => {});
    await drain();
    expect(await told()).toEqual([]);
    phone.canShow = null;
    await started();
    expect(await told()).toEqual([said('task', 'failed', 'Milch')]);
    await started();
    expect(await told()).toEqual([]);
  });

  it('is not called late any more once it was carried out', async () => {
    let show = () => {};
    phone.pending = [event];
    phone.createEvent.mockRejectedValueOnce(coreError(Facts.unreached('no route')));
    phone.canShow = new Promise((resolve) => (show = resolve));
    await drain();
    await opened();
    expect(phone.cleared).toEqual(['e']);
    show();
    expect(await told()).toEqual([]);
  });

  // Every change in the app drains the queue, the failure of a request itself
  // among them.
  it('is left alone for a few minutes, unless you open the app', async () => {
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000_000);
    phone.pending = [event, task];
    phone.createEvent.mockRejectedValue(coreError(Facts.unreached('no route')));
    await drain();
    expect(phone.cleared).toEqual(['t']);
    now.mockReturnValue(1_000_000 + 4 * 60_000);
    phone.pending = [event, { ...task, id: 't2' }];
    expect(await drain()).toBe(true);
    expect(phone.cleared).toEqual(['t', 't2']);
    expect(phone.createEvent).toHaveBeenCalledTimes(1);
    now.mockReturnValue(1_000_000 + 5 * 60_000);
    await drain();
    expect(phone.createEvent).toHaveBeenCalledTimes(2);
    // A clock set back does not hold it.
    now.mockReturnValue(1000);
    await drain();
    expect(phone.createEvent).toHaveBeenCalledTimes(3);
    await opened();
    expect(phone.createEvent).toHaveBeenCalledTimes(4);
    now.mockRestore();
  });

  it('stays also where that cannot be kept to be said', async () => {
    phone.pending = [event];
    phone.createEvent.mockRejectedValue(coreError(Facts.unreached('no route')));
    phone.full = true;
    await drain();
    expect(phone.cleared).toEqual([]);
  });
});

describe('a check-off on the widget', () => {
  it('says where it was made, so a refusal stays in the list', async () => {
    phone.pending = [tap];
    phone.applyTaskToggle.mockRejectedValue(coreError(Facts.plain('forbidden', 'read only')));
    expect(await drain()).toBe(true);
    expect(phone.applyTaskToggle).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'task-1' }),
      expect.objectContaining({ id: 'list-1' }),
      expect.anything(),
      { by: 'widget' },
    );
    expect(phone.cleared).toEqual(['w']);
    expect(await told()).toEqual([]);
  });

  it('is planned with what the one before it left', async () => {
    const other = { ...tap, id: 'w2', itemId: 'task-2' };
    const rows = (first: string) => [
      { id: 'task-1', list_id: 'list-1', status: first },
      { id: 'task-2', list_id: 'list-1', status: 'open' },
    ];
    phone.pending = [tap, other];
    phone.getTasks.mockResolvedValueOnce(rows('open')).mockResolvedValue(rows('completed'));
    await drain();
    expect(phone.applyTaskToggle.mock.calls.map((call) => [call[0].id, call[2]])).toEqual([
      ['task-1', rows('open')],
      ['task-2', rows('completed')],
    ]);
    expect(phone.cleared).toEqual(['w', 'w2']);
  });

  it('stays only while its list cannot be read', async () => {
    phone.pending = [tap];
    phone.getTasks.mockRejectedValueOnce(new Error('internal: locked'));
    await drain();
    expect(phone.cleared).toEqual([]);
    phone.getTasks.mockResolvedValue([]);
    await drain();
    expect(phone.cleared).toEqual(['w']);
    expect(phone.applyTaskToggle).not.toHaveBeenCalled();
  });
});
