import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  type Asker,
  type EventBrought,
  markShownInNotice,
  type Step,
  UNASKED,
} from '@aperio/shared';

import '../api/host';
import { LOSES, asksFirst, brought } from '../testing/bringing';
import { anEvent } from '../testing/items';
import { refused } from '../testing/removals';
import { useBringEvent } from './useBringEvent';

/**
 * An event moved, copied or duplicated from a surface without a dialog of its own. The
 * dialog that waits is the stack's (`StepWriteDialog.test.tsx`); here it only says when it
 * is up, and what it says.
 */

const invokeMock = vi.hoisted(() => vi.fn<[string, unknown?], Promise<unknown>>());
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
const h = vi.hoisted(() => ({
  told: [] as string[],
  reloads: 0,
  /** The answer is there before the dialog is up. */
  isQuick: false,
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => h.told.push(text),
}));
vi.mock('./dialogStateContext', () => {
  const waiting =
    (name: string) => (failure: (err: unknown) => string) => async (run: () => Promise<unknown>) => {
      if (h.isQuick) return run();
      h.told.push(name);
      try {
        return await run();
      } catch (err) {
        h.told.push(`${name}: ${failure(err)}`);
        throw markShownInNotice(err);
      }
    };
  const readWait = waiting('Liest');
  const stepWriteWait = (failure: (err: unknown) => string) => {
    const wait = waiting('Schreibt')(failure);
    return (inSteps: boolean, run: () => Promise<unknown>) => (inSteps ? wait(run) : run());
  };
  const state = { invalidateData: () => void (h.reloads += 1), readWait, stepWriteWait };
  return { useDialogState: () => state };
});

const SERIES = anEvent({ id: 'e1', calendar_id: 'c1', title: 'Teamrunde', recurrence: { rrule: 'FREQ=DAILY', exceptions: [] } });
const YES: Asker = { ask: () => Promise.resolve('yes'), done: () => {} };

/** Moves `SERIES`; what became of it. */
async function move(answer: (payload: unknown) => Step<EventBrought>, asker: Asker = YES) {
  invokeMock.mockImplementation(async (_command, payload) => answer(payload));
  const { result } = renderHook(() => useBringEvent());
  return act(() => result.current(SERIES, { way: 'move', into: 'c2' }, asker));
}

afterEach(() => {
  cleanup();
  invokeMock.mockReset();
  Object.assign(h, { told: [], reloads: 0, isQuick: false });
});

describe('an event moved from the sidebar or a view', () => {
  it('is announced, and the views read again', async () => {
    const told = await move(() => brought('Verschoben.'));
    expect(told).toMatchObject({ said: 'Verschoben.', stands: 'whole' });
    expect(h).toMatchObject({ told: ['Liest', 'Verschoben.'], reloads: 1 });
  });

  it('is written in the dialog that waits where that takes long', async () => {
    const steps = { ...LOSES, then: { in_steps: true } };
    await move(asksFirst(steps, brought('Verschoben.')));
    expect(h.told).toEqual(['Liest', 'Schreibt', 'Verschoben.']);
  });

  it('is read there where only a part of it stands, or it is refused, and not said twice', async () => {
    const steps = { ...LOSES, then: { in_steps: true } };
    const half = await move(asksFirst(steps, brought('Nur zum Teil.', { stands: 'partly' })));
    expect(half).toMatchObject({ said: 'Nur zum Teil.', stands: 'partly' });
    expect(h).toMatchObject({ told: ['Liest', 'Schreibt', 'Schreibt: Nur zum Teil.'], reloads: 1 });

    h.told.length = 0;
    const no = await move(() => refused('Das nimmt der Kalender nicht.'));
    expect(no).toMatchObject({ said: 'Das nimmt der Kalender nicht.', stands: 'nothing' });
    expect(h.told).toEqual(['Liest', 'Liest: Das nimmt der Kalender nicht.']);
  });

  it('is announced where no dialog was up by then', async () => {
    h.isQuick = true;
    await move(() => refused('Das nimmt der Kalender nicht.'));
    expect(h.told).toEqual(['Das nimmt der Kalender nicht.']);
  });

  it('leaves everything as it was where the question got no answer', async () => {
    expect(await move(asksFirst(LOSES, brought('Verschoben.')), UNASKED)).toBeNull();
    expect(h).toMatchObject({ told: ['Liest'], reloads: 0 });
  });
});
