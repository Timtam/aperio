import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import { createElement } from 'react';
import { dayWindowWrites } from '@aperio/shared';

import { getUserPref, setUserPref } from '../api/client';
import { TaskCascadeProvider, type TaskCascadeContextValue } from './TaskCascadeProvider';
import { useTaskCascadeEnabled } from './taskCascadeContext';

/**
 * The desktop's day-window write-back: after a quiet period, the pair is
 * written against its two keys read fresh, and which key and in which order
 * is the core's (`dayWindowWrites`): a key whose value moves, or whose stored
 * text spells something else, so a pair merged out of order from two
 * devices' edits does not go on reading as the whole day; never the default
 * of a key not stored; nothing while a read fails. The phone writes by the
 * same answer (`dayWindowEdit.phone.test.ts`).
 */

const h = vi.hoisted(() => ({
  prefsChanged: null as ((event: { payload: string[] }) => void) | null,
}));

vi.mock('../api/client', () => ({
  getUserPref: vi.fn(() => Promise.resolve(null)),
  setUserPref: vi.fn(() => Promise.resolve()),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, handler: (event: { payload: string[] }) => void) => {
    if (name === 'user-prefs-changed') h.prefsChanged = handler;
    return Promise.resolve(() => {});
  },
}));
// The real door, watched: the provider must ask it and write its answer.
vi.mock('@aperio/shared', async (importOriginal) => {
  const real = await importOriginal<typeof import('@aperio/shared')>();
  return { ...real, dayWindowWrites: vi.fn(real.dayWindowWrites) };
});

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
    expect(await windowWrites()).toEqual([
      [START, '600'],
      [END, '1440'],
    ]);
  });

  it('heals a pair out of order also when a pick is undone inside the quiet period', async () => {
    const p = await mount({ [START]: '1080', [END]: '420' });
    unmount = p.unmount;
    // Arrow up and back down on the end: the window ends where it read.
    act(() => p.current().setDayWindow(0, 1410));
    act(() => p.current().setDayWindow(0, 1440));
    expect(await windowWrites()).toEqual([
      [START, '0'],
      [END, '1440'],
    ]);
  });

  it('writes the end first where the start passes the stored end', async () => {
    const p = await mount({ [START]: '420', [END]: '1080' });
    unmount = p.unmount;
    act(() => p.current().setDayWindow(1200, 1230));
    expect(await windowWrites()).toEqual([
      [END, '1230'],
      [START, '1200'],
    ]);
  });

  it('asks the core which keys to write, and writes what it answers', async () => {
    const p = await mount({ [START]: '420', [END]: '1080' });
    unmount = p.unmount;
    vi.mocked(dayWindowWrites).mockClear();
    vi.mocked(dayWindowWrites).mockReturnValueOnce([{ edge: 'end', text: '999' }]);
    act(() => p.current().setDayWindow(480, 1080));
    expect(await windowWrites()).toEqual([[END, '999']]);
    expect(dayWindowWrites).toHaveBeenCalledWith({ start: '420', end: '1080' }, 480, 1080);
  });

  it('writes nothing while the read of an edge fails', async () => {
    const p = await mount({ [START]: '420', [END]: '1080' }, END);
    unmount = p.unmount;
    expect(p.current().dayEndMin).toBe(1440);
    // Writing the end would put its default over the stored 18:00; the start
    // alone would store 20:00 to 18:00, which reads as the whole day.
    act(() => p.current().setDayWindow(1200, 1440));
    expect(await windowWrites()).toEqual([]);
  });

  it('drops a pick when a sync round re-reads inside the quiet period', async () => {
    const p = await mount({ [START]: '1080', [END]: '420' });
    unmount = p.unmount;
    act(() => p.current().setDayWindow(600, 1440));
    await act(async () => {
      h.prefsChanged?.({ payload: ['tasks.cascadeStatusCoupling'] });
      await Promise.resolve();
    });
    // Neither the pick nor half of it: the store keeps what it held.
    expect(await windowWrites()).toEqual([]);
  });

  it('leaves an edge that is not stored', async () => {
    const p = await mount({});
    unmount = p.unmount;
    act(() => p.current().setDayWindow(0, 1320));
    expect(await windowWrites()).toEqual([[END, '1320']]);
  });
});
