import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';
import type { Task, TaskList } from '../api/types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

const announce = vi.fn();
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

// The announcement is the thing under test, so `t` returns the key plus its
// interpolations rather than prose — an assertion on German text would break on
// every wording change and tell us nothing about the behaviour.
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars ? `${key}(${JSON.stringify(vars)})` : key,
  }),
}));

const invalidateData = vi.fn();
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData }),
}));

const { pressMe, CASCADE } = vi.hoisted(() => ({
  pressMe: vi.fn(async (_listId: string) => null),
  CASCADE: { autoSelfAssign: false },
}));
vi.mock('./currentUser', () => ({ currentUserForPress: pressMe }));

const LIST: TaskList = {
  id: 'L1',
  name: 'List',
  color: null,
  color_label: null,
  default_sound: null,
  embedded_in_calendar: null,
  read_only: false,
  account_id: 'local',
  parent_id: null,
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
};

const task = (id: string, parent_id: string | null = null): Task => ({
  id,
  list_id: 'L1',
  title: `task ${id}`,
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  scheduled_date: null,
  scheduled_time: null,
  scheduled_end_time: null,
  deadline_date: null,
  deadline_time: null,
  deadline_reminder_days: null,
  recurrence: null,
  resurface_date: null,
  series_id: null,
  parent_id,
  section_id: null,
  color_label: null,
  reminders: [],
  sound: null,
  assignees: [],
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  completed_at: null,
  etag: null,
});

let TASKS: Task[] = [];
vi.mock('./useTasks', () => ({
  useTasks: () => ({
    tasks: TASKS,
    taskListById: new Map([['L1', LIST]]),
  }),
}));

vi.mock('./taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    effectiveForList: () => ({ cascade: true, autoDate: false }),
    checkoffMode: 'binary',
    autoSelfAssign: CASCADE.autoSelfAssign,
  }),
}));

import { invoke } from '@tauri-apps/api/core';
import { useTaskStatusActions } from './useTaskStatusToggle';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * What a screen-reader user hears when a check-off does NOT fully work.
 *
 * The desktop used to answer a failed cascade with `console.warn` and nothing
 * else: the row was checked off, part of the family had already changed in the
 * store, and the app said nothing at all. On the surface where the aria-live
 * announcement IS the feedback, silence is the worst available outcome — worse
 * than a wrong count, because there is nothing to notice.
 */
describe('useTaskStatusActions — what the user is told', () => {
  beforeEach(() => {
    announce.mockClear();
    invalidateData.mockClear();
    vi.mocked(invoke).mockReset();
    TASKS = [task('root'), task('kid', 'root')];
  });

  afterEach(() => {
    vi.mocked(invoke).mockReset();
    pressMe.mockClear();
    CASCADE.autoSelfAssign = false;
  });

  it('asks who you are once per press, which asks even a waiting account (G14)', async () => {
    CASCADE.autoSelfAssign = true;
    vi.mocked(invoke).mockResolvedValue({});
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    // Root and kid are written; the list is asked once for both.
    expect(pressMe.mock.calls).toEqual([['L1']]);
    expect(invoke).toHaveBeenCalledTimes(2);
    // The next press asks again.
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(pressMe.mock.calls).toEqual([['L1'], ['L1']]);
  });

  it('announces the status and the cascade count when every write lands', async () => {
    vi.mocked(invoke).mockResolvedValue({});
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(announce).toHaveBeenCalledTimes(1);
    expect(announce.mock.calls[0][0]).toContain('cascadeSuffix');
    expect(announce.mock.calls[0][0]).toContain('"count":1');
  });

  it('says so when the focused task itself could not be written', async () => {
    // The root write is planned first, so this is the row the user acted on.
    vi.mocked(invoke).mockRejectedValue(new Error('provider said no'));
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(announce).toHaveBeenCalledTimes(1);
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('statusChangeFailed');
    expect(said).toContain('provider said no');
    // And it must NOT claim the task changed status.
    expect(said).not.toContain('completedAnnounce');
  });

  it('says a refusal the host rejected with in words, never "[object Object]"', async () => {
    // A Tauri command rejects with a plain {code, message} object.
    vi.mocked(invoke).mockRejectedValue(coreError(Facts.busy()));
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('statusChangeFailed');
    expect(said).toContain('dialogs.event.writeError.providerBusy');
    expect(said).not.toContain('[object Object]');
    expect(said).not.toContain('provider-busy');
  });

  it('never says nothing was changed when the root fails after its family changed (277)', async () => {
    // The root is turned away by a busy provider; the child's write, made
    // anyway, lands.
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.busy()))
      .mockResolvedValueOnce({});
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('statusChangeFailed');
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).not.toContain('dialogs.event.writeError.providerBusy');
  });

  it('never says nothing was changed when the root is busy and its family may have changed (277)', async () => {
    // The root is turned away by a busy provider; the child's answer is lost,
    // so its write may have landed.
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.busy()))
      .mockRejectedValueOnce({ code: 'network', message: 'connection reset' });
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('statusChangeFailed');
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).not.toContain('dialogs.event.writeError.providerBusy');
  });

  it('says a root saved in part with its status as changed, never "could not change" (277)', async () => {
    // Vikunja: the task's fields and its done went out, then the assignees
    // were turned away busy; the child's write lands.
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())))
      .mockResolvedValueOnce({});
    const { result } = renderHook(() => useTaskStatusActions());
    let changed: boolean | undefined;
    await act(async () => {
      changed = await result.current.set(TASKS[0], 'completed');
    });
    expect(changed).toBe(true);
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).not.toContain('statusChangeFailed');
  });

  it('says what of the family did not take after a root saved in part with its status', async () => {
    // Review round 19 of #128: a subtask that kept its status went unsaid.
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())))
      .mockRejectedValueOnce(coreError(Facts.busy()));
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(announce).toHaveBeenCalledTimes(1);
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).toContain('dialogs.task.subtasks.familyNotAll');
  });

  it('says nothing of a family member whose save stood in part with its status', async () => {
    // Review round 21 of #128: it took the new status, yet the sentence said
    // it did not.
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())))
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())));
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(announce).toHaveBeenCalledTimes(1);
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).not.toContain('dialogs.task.subtasks.familyNotAll');
  });

  it('hands a failure to the surface that says where it shows', async () => {
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())))
      .mockResolvedValueOnce({});
    const { result } = renderHook(() => useTaskStatusActions());
    const say = { done: vi.fn(), failed: vi.fn() };
    await act(async () => {
      await result.current.set(TASKS[0], 'completed', say);
    });
    expect(say.failed.mock.calls).toEqual([
      [expect.stringContaining('dialogs.event.writeError.partlySaved')],
    ]);
    expect(say.done).not.toHaveBeenCalled();
    expect(announce).not.toHaveBeenCalled();
  });

  it('keeps nothing of the family for later once the task itself did not change', async () => {
    const kept = () =>
      vi.mocked(invoke).mock.calls.map(([, sent]) => (sent as { mayWait?: boolean }).mayWait);
    const press = async () => {
      vi.mocked(invoke).mockResolvedValueOnce({});
      const { result } = renderHook(() => useTaskStatusActions());
      await act(async () => void (await result.current.set(TASKS[0], 'completed')));
    };
    vi.mocked(invoke).mockRejectedValueOnce(coreError(Facts.busy()));
    await press();
    expect(kept()).toEqual([true, false]);
    vi.mocked(invoke).mockClear();
    // Its status stands there all the same: the family follows it.
    vi.mocked(invoke).mockRejectedValueOnce(
      coreError(Facts.partlySaved('assignees', Facts.busy())),
    );
    await press();
    expect(kept()).toEqual([true, true]);
  });

  it('still says "could not change" where the status itself was turned away', async () => {
    vi.mocked(invoke)
      .mockRejectedValueOnce(coreError(Facts.partlySaved('status', Facts.busy())))
      .mockResolvedValueOnce({});
    const { result } = renderHook(() => useTaskStatusActions());
    let changed: boolean | undefined;
    await act(async () => {
      changed = await result.current.set(TASKS[0], 'completed');
    });
    expect(changed).toBe(false);
    expect(announce.mock.calls[0][0] as string).toContain('statusChangeFailed');
  });

  it('reports how much of the cascade landed when only part of it failed', async () => {
    // Root succeeds, the child does not.
    vi.mocked(invoke)
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('child rejected'));
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    const said = announce.mock.calls[0][0] as string;
    expect(said).toContain('cascadePartial');
    expect(said).toContain('"applied":0');
    expect(said).toContain('"total":1');
    expect(said).toContain('"failed":1');
  });

  it('attempts every write even after one is rejected', async () => {
    // Stopping at the first failure left an arbitrary prefix applied, and which
    // prefix depended on nothing the user could see.
    TASKS = [task('root'), task('a', 'root'), task('b', 'root')];
    vi.mocked(invoke)
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('a rejected'))
      .mockResolvedValueOnce({});
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(invoke).toHaveBeenCalledTimes(3);
  });

  it('refreshes the view even when a write failed', async () => {
    // Whatever landed before the failure is real; a view still showing the old
    // state is a view that disagrees with the store.
    vi.mocked(invoke)
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('child rejected'));
    const { result } = renderHook(() => useTaskStatusActions());
    await act(async () => {
      await result.current.set(TASKS[0], 'completed');
    });
    expect(invalidateData).toHaveBeenCalled();
  });
});
