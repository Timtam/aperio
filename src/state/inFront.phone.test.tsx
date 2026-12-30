import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { hostTold, installHost } from '@aperio/shared';

import { hostThat } from '@aperio/shared/testing/host';
import { storedSettings } from '../testing/settings';
import { keyed } from '@aperio/shared/testing/removals';
import { aReport, aStanding, failedWith, newsOf } from '@aperio/shared/testing/syncStanding';

// When the phone tells the host that somebody has it in front, and what it does with what
// the host tells of the sync.

const h = vi.hoisted(() => ({
  state: 'active',
  change: (_: string) => {},
  asked: [] as string[],
  follow: 0,
  said: [] as string[],
  reloads: 0,
  standing: null as unknown,
}));
const native = vi.hoisted(() => ({
  AppState: {
    get currentState() {
      return h.state;
    },
    addEventListener: (_: string, heard: (state: string) => void) => {
      h.change = heard;
      return { remove: () => {} };
    },
  },
}));
vi.mock('react-native', () => native);
vi.mock('../../mobile/node_modules/react-native', () => native);
vi.mock('../../mobile/src/state/backgroundSync', () => ({
  initBackgroundSync: () => Promise.resolve(),
  followBackgroundInterval: () => Promise.resolve(void (h.follow += 1)),
}));
vi.mock('../../mobile/src/a11y/speechHold', () => ({
  announceAround: (text: string) => void h.said.push(text),
}));
vi.mock('../../mobile/src/state/cacheObserver', () => ({
  notifyDataReload: () => void (h.reloads += 1),
}));
const translated = vi.hoisted(() => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t, i18n: { language: 'de' } }) };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);

const IN_FRONT = '../../mobile/src/state/useInFront';
const STANDING = '../../mobile/src/state/useSyncStanding';
const load = <T,>(path: string) => import(/* @vite-ignore */ path) as Promise<T>;

beforeEach(() => {
  Object.assign(h, { state: 'active', asked: [], follow: 0, said: [], reloads: 0 });
  installHost(
    hostThat({
      app_in_front: ({ yes }) => void h.asked.push(yes ? 'front' : 'away'),
      send_before_leaving: () => void h.asked.push('send'),
      get_sync_status: () => h.standing,
    }),
  );
});

describe('whether somebody has the app in front', () => {
  const mounted = async () => {
    const { useInFront } = await load<{ useInFront: () => void }>(IN_FRONT);
    return renderHook(() => useInFront());
  };

  it('is told as it opens, is left and comes back', async () => {
    await mounted();
    expect(h.asked).toEqual(['front']);
    // The notification shade, or a call that comes in.
    act(() => h.change('inactive'));
    expect(h.asked).toEqual(['front']);
    act(() => h.change('background'));
    expect(h.asked).toEqual(['front', 'away', 'send']);
    act(() => h.change('active'));
    expect(h.asked).toEqual(['front', 'away', 'send', 'front']);
  });

  it('is not told where the system starts the app for a round', async () => {
    h.state = 'background';
    await mounted();
    expect(h.asked).toEqual([]);
  });
});

describe('what the host tells of the sync', () => {
  type Hooks = {
    useSyncNews: () => void;
    useSyncFlag: () => number | '!' | undefined;
  };
  const tell = (...told: Parameters<typeof newsOf>) =>
    act(async () => hostTold({ kind: 'sync_status', of: newsOf(...told) }));

  it('is said where somebody has to know it', async () => {
    const { useSyncNews } = await load<Hooks>(STANDING);
    renderHook(() => useSyncNews());
    const said = keyed('syncStatus.announceSynced');
    await tell(aStanding(), { said, report: aReport() });
    expect(h.said).toEqual([]);
    expect(h.reloads).toBe(0);
    await tell(aStanding(), { said, report: aReport({ applied: 1 }) });
    expect(h.reloads).toBe(1);

    const why = keyed('syncStatus.announceFailure');
    await tell(failedWith('network', 'noConnection', 'errorNetwork'), {
      said: why,
      urgent: true,
    });
    expect(h.said).toEqual(['syncStatus.announceFailure']);
  });

  it('is flagged on the tab, which is not drawn again with every round', async () => {
    h.standing = aStanding();
    const { useSyncFlag } = await load<Hooks>(STANDING);
    let drawn = 0;
    const { result } = renderHook(() => {
      drawn += 1;
      return useSyncFlag();
    });
    await act(async () => {});
    const before = drawn;
    await tell(aStanding({ in_flight: true, tone: 'uploading' }));
    await tell(aStanding(), { report: aReport() });
    expect(drawn).toBe(before);
    expect(result.current).toBeUndefined();
    await tell(aStanding({ conflicts: 2, tone: 'conflict', needs_you: true }));
    expect(result.current).toBe(2);
    await tell(failedWith('network', 'noConnection', 'errorNetwork'));
    expect(result.current).toBe('!');
  });
});

it('has the round of the system follow the refresh interval', async () => {
  const { useInFront } = await load<{ useInFront: () => void }>(IN_FRONT);
  await storedSettings({ refreshMinutes: 5 });
  renderHook(() => useInFront());
  await storedSettings({ refreshMinutes: 5, weekStartsOn: 0 });
  expect(h.follow).toBe(0);
  await storedSettings({ refreshMinutes: 30 });
  expect(h.follow).toBe(1);
});
