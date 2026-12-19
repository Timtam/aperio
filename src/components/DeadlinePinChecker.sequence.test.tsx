import { describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';

/**
 * The silent deadline pin writes its tasks one after the other, as the phone
 * does (`runDeadlinePin` in mobile/src/state/useDayStartChecks.ts): side by
 * side, many pinned tasks set off the provider's throttling by themselves.
 */

const h = vi.hoisted(() => ({
  sent: [] as string[],
  answers: [] as (() => void)[],
  tasks: [
    { id: 't1', list_id: 'l1', deadline_date: '2026-10-18', scheduled_date: null },
    { id: 't2', list_id: 'l1', deadline_date: '2026-10-18', scheduled_date: null },
    { id: 't3', list_id: 'l1', deadline_date: '2026-10-18', scheduled_date: null },
  ],
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: { task: { id: string } }) => {
    if (cmd !== 'update_task') return Promise.resolve(null);
    h.sent.push(args.task.id);
    return new Promise((resolve) => h.answers.push(() => resolve({})));
  },
}));
vi.mock('@aperio/shared', async () => ({
  ...(await vi.importActual<typeof import('@aperio/shared')>('@aperio/shared')),
  filterDeadlinePinTargets: () => h.tasks,
}));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
vi.mock('../intl/taskDay', () => ({ todayIsoKey: () => '2026-10-18' }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: h.tasks, loading: false }) }));
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => ({ l1: null }) }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ mode: { kind: 'none' }, invalidateData: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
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

describe('the silent deadline pin', () => {
  it('writes one task after the other', async () => {
    render(<DeadlinePinChecker />);
    await act(async () => {
      await Promise.resolve();
    });
    expect(h.sent).toEqual(['t1']);
    for (const next of [['t1', 't2'], ['t1', 't2', 't3']]) {
      await act(async () => {
        h.answers.shift()?.();
        await Promise.resolve();
      });
      expect(h.sent).toEqual(next);
    }
  });
});
