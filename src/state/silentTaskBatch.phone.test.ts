import { describe, expect, it } from 'vitest';

import type { Task } from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * The phone's silent day-start batch (`mobile/src/state/silentTaskBatch.ts`),
 * the twin of the desktop's: one write after the other, each onto a fresh read
 * of the task; a task open on a screen, gone, moved or changed since the plan
 * is left alone. The phone has no test runner of its own, so its module runs
 * here.
 */

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_BATCH = '../../mobile/src/state/silentTaskBatch';

interface Deps {
  laneOf: (task: Task) => string;
  current: (task: Task) => Promise<Task | null>;
  isOpen: (task: Task) => boolean;
  write: (task: Task, before: Task) => Promise<Task>;
  log: (level: 'info' | 'warn', line: string) => void;
}
type Batch = (
  what: string,
  targets: readonly Task[],
  change: (task: Task) => Task,
  deps: Deps,
) => Promise<{ written: Task[]; saved: Task[]; failure: unknown }>;

async function batch(): Promise<Batch> {
  const phone = (await import(/* @vite-ignore */ PHONE_BATCH)) as { writeSilentBatch: Batch };
  return phone.writeSilentBatch;
}

function task(id: string, list = 'l1', extra: Partial<Task> = {}): Task {
  return { id, list_id: list, scheduled_date: '2026-10-17', status: 'open', ...extra } as Task;
}

/** The store as the bridge reads it, what was written, and what was logged. */
function fixture(
  tasks: Task[],
  opts: { open?: string[]; refuse?: Record<string, unknown>; accounts?: Record<string, string> } = {},
) {
  const sent: Task[] = [];
  const shown: Task[] = [];
  const logged: string[] = [];
  const deps: Deps = {
    laneOf: (t) => `account:${opts.accounts?.[t.list_id] ?? 'a'}`,
    current: async (t) => tasks.find((now) => now.id === t.id) ?? null,
    isOpen: (t) => (opts.open ?? []).includes(t.id),
    write: async (t, before) => {
      sent.push(t);
      shown.push(before);
      const refusal = opts.refuse?.[t.id];
      if (refusal !== undefined) throw refusal;
      return { ...t, pending: 'not_sent' };
    },
    log: (_level, line) => logged.push(line),
  };
  return { deps, sent, shown, logged };
}

const today = (t: Task): Task => ({ ...t, scheduled_date: '2026-10-18' });

describe('the phone silent day-start batch', () => {
  it("writes one after the other onto the bridge's copy", async () => {
    const planned = [task('t1'), task('t2')];
    const f = fixture([planned[0], { ...planned[1], title: 'renamed' }]);
    const { written, saved, failure } = await (await batch())('pin', planned, today, f.deps);
    expect(failure).toBeNull();
    expect(written).toEqual(planned);
    // The tasks as saved, for the sentence to say which wait; and each save
    // says what it was made from.
    expect(saved.map((t) => t.pending)).toEqual(['not_sent', 'not_sent']);
    expect(f.shown).toEqual([planned[0], { ...planned[1], title: 'renamed' }]);
    expect(f.sent).toEqual([
      expect.objectContaining({ id: 't1', scheduled_date: '2026-10-18' }),
      expect.objectContaining({ id: 't2', title: 'renamed', scheduled_date: '2026-10-18' }),
    ]);
  });

  it('writes nothing for a task already on the day, and counts it neither way', async () => {
    const planned = [task('t1'), task('c', 'l1', { scheduled_date: '2026-10-18' })];
    const f = fixture(planned, { refuse: { t1: { code: 'network', message: 'offline' } } });
    const { written, failure } = await (await batch())('carry-over', planned, today, f.deps);
    expect(f.sent.map((t) => t.id)).toEqual(['t1']);
    expect(written).toEqual([]);
    // Nothing else landed: the failure is not "partly saved".
    expect(failure).toEqual({ code: 'network', message: 'offline' });
  });

  it('leaves alone what is open on a screen, gone, moved, or changed since the plan', async () => {
    const planned = [
      task('open'),
      task('gone'),
      task('moved'),
      task('replanned'),
      task('done'),
      task('due'),
      task('kept'),
    ];
    const f = fixture(
      [
        planned[0],
        { ...planned[2], list_id: 'l2' },
        { ...planned[3], scheduled_date: '2026-10-25' },
        { ...planned[4], status: 'completed' },
        { ...planned[5], deadline_date: '2026-10-30' },
        planned[6],
      ],
      { open: ['open'] },
    );
    const { written } = await (await batch())('carry-over to today', planned, today, f.deps);
    expect(written.map((t) => t.id)).toEqual(['kept']);
    expect(f.sent.map((t) => t.id)).toEqual(['kept']);
    expect(f.logged).toEqual(['day-start: carry-over to today left 6 task(s) alone (open or changed)']);
  });

  it('lets the other tasks go after a refusal, and after a busy provider', async () => {
    const planned = [task('t1'), task('t2'), task('t3'), task('t4', 'l2')];
    const f = fixture(planned, {
      accounts: { l1: 'a', l2: 'b' },
      refuse: {
        t1: { code: 'not_found', message: 'gone' },
        t2: coreError(Facts.busy()),
      },
    });
    const { written, failure } = await (await batch())('pin', planned, today, f.deps);
    // t3 shares t2's busy account: what cannot go now is kept on this device.
    expect(f.sent.map((t) => t.id)).toEqual(['t1', 't2', 't3', 't4']);
    expect(written.map((t) => t.id)).toEqual(['t3', 't4']);
    expect(failure).not.toBeNull();
    expect(f.logged[0]).toMatch(/^day-start: pin wrote 2 of 4: /);
  });

  it('sees a screen that opened while it read the task', async () => {
    const planned = [task('t1'), task('t2')];
    const open: string[] = [];
    const f = fixture(planned);
    const read = f.deps.current;
    // The editor of t2 opens while the bridge reads t2.
    f.deps.current = async (t) => {
      if (t.id === 't2') open.push('t2');
      return read(t);
    };
    f.deps.isOpen = (t) => open.includes(t.id);
    const { written } = await (await batch())('pin', planned, today, f.deps);
    expect(written.map((t) => t.id)).toEqual(['t1']);
    expect(f.sent.map((t) => t.id)).toEqual(['t1']);
  });
});
