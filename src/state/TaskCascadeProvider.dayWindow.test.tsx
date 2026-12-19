import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import { createElement } from 'react';

import { getUserPref, setUserPref } from '../api/client';
import { TaskCascadeProvider, type TaskCascadeContextValue } from './TaskCascadeProvider';
import { useTaskCascadeEnabled } from './taskCascadeContext';

/**
 * The desktop's day-window write-back: a key is written only when its value
 * moves (the debounced write-back), and an edge that does not move is written
 * when its stored text spells something else, so a pair merged out of order
 * from two devices' edits does not go on reading as the whole day. A key not
 * stored, or whose read failed, is never written for that. The phone writes
 * by the same rule (`dayWindowEdit.phone.test.ts`).
 */

vi.mock('../api/client', () => ({
  getUserPref: vi.fn(() => Promise.resolve(null)),
  setUserPref: vi.fn(() => Promise.resolve()),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
}));

const START = 'calendar.dayStartMin';
const END = 'calendar.dayEndMin';

function Probe({ onValue }: { onValue: (v: TaskCascadeContextValue) => void }) {
  onValue(useTaskCascadeEnabled());
  return null;
}

async function mount(prefs: Record<string, string>, failing?: string) {
  vi.mocked(getUserPref).mockImplementation((key: string) =>
    key === failing ? Promise.reject(new Error('read failed')) : Promise.resolve(prefs[key] ?? null),
  );
  vi.mocked(setUserPref).mockClear();
  const holder: { value: TaskCascadeContextValue | null } = { value: null };
  let view: ReturnType<typeof render> | null = null;
  await act(async () => {
    view = render(
      createElement(TaskCascadeProvider, {
        children: createElement(Probe, {
          onValue: (v: TaskCascadeContextValue) => {
            holder.value = v;
          },
        }),
      }),
    );
  });
  for (let i = 0; i < 20 && (holder.value === null || holder.value.hydrating); i += 1) {
    await act(async () => {
      await Promise.resolve();
    });
  }
  return {
    current: () => holder.value as TaskCascadeContextValue,
    unmount: () => view?.unmount(),
  };
}

/** The window writes, after the write-back's quiet period. */
async function windowWrites(): Promise<[string, string][]> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 250));
  });
  return vi
    .mocked(setUserPref)
    .mock.calls.filter(([key]) => key === START || key === END)
    .map(([key, value]) => [key, value] as [string, string]);
}

let unmount: (() => void) | undefined;
afterEach(() => {
  unmount?.();
  unmount = undefined;
});

describe("the desktop's day-window write-back", () => {
  it('writes only the edge that moved', async () => {
    const p = await mount({ [START]: '420', [END]: '1080' });
    unmount = p.unmount;
    act(() => p.current().setDayWindow(480, 1080));
    expect(await windowWrites()).toEqual([[START, '480']]);
  });

  it('writes the untouched edge of a pair stored out of order', async () => {
    const p = await mount({ [START]: '1080', [END]: '420' });
    unmount = p.unmount;
    expect([p.current().dayStartMin, p.current().dayEndMin]).toEqual([0, 1440]);
    act(() => p.current().setDayWindow(600, 1440));
    const writes = await windowWrites();
    expect(writes).toHaveLength(2);
    expect(writes).toEqual(expect.arrayContaining([[START, '600'], [END, '1440']]));
  });

  it('never writes the default of an edge whose read failed', async () => {
    const p = await mount({ [START]: '420', [END]: '1080' }, END);
    unmount = p.unmount;
    expect(p.current().dayEndMin).toBe(1440);
    act(() => p.current().setDayWindow(480, 1440));
    expect(await windowWrites()).toEqual([[START, '480']]);
  });

  it('leaves an edge that is not stored', async () => {
    const p = await mount({});
    unmount = p.unmount;
    act(() => p.current().setDayWindow(0, 1320));
    expect(await windowWrites()).toEqual([[END, '1320']]);
  });
});
