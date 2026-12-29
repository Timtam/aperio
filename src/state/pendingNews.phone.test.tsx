import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

import { hostTold, installHost, type ToldNews } from '@aperio/shared';

import { hostThat } from '../testing/host';
import { words } from '../testing/removals';

/**
 * The phone says once what became of the changes that waited
 * (`mobile/src/state/usePendingNews.ts`), as the desktop does: collected, and
 * only while somebody hears it. The phone has no test runner of its own, so its
 * hook runs here.
 */

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_HOOK = '../../mobile/src/state/usePendingNews';
const PHONE_SPEECH = '../../mobile/src/a11y/speechHold';
const PHONE_NOTICE = '../../mobile/src/state/requestNotice';

const h = vi.hoisted(() => ({
  app: { currentState: 'active' },
  toApp: (() => {}) as () => void,
  watching: 0,
  locked: false,
  /** What came since it was last asked for, a sentence each. */
  news: [] as string[],
  refused: [] as string[],
  over: [] as string[],
  asked: 0,
  /** What it was told that was requested. */
  requested: [] as unknown[],
  said: [] as [string, unknown][],
  alerts: [] as string[],
  /** Nothing can be stored any more. */
  full: false,
  finished: (() => {}) as (announcement: string) => void,
}));
const phone = vi.hoisted(() => ({
  reactNative: () => ({
    Alert: { alert: (_title: string, text: string) => h.alerts.push(text) },
    AccessibilityInfo: {
      announceForAccessibility: (text: string) => h.said.push([text, undefined]),
      announceForAccessibilityWithOptions: (text: string, options: unknown) =>
        h.said.push([text, options]),
      isScreenReaderEnabled: async () => true,
      addEventListener: (_name: string, tell: (event: { announcement: string }) => void) => {
        h.finished = (announcement) => tell({ announcement });
        return { remove: () => (h.finished = () => {}) };
      },
    },
    Platform: { OS: 'ios' },
    AppState: {
      get currentState() {
        return h.app.currentState;
      },
      addEventListener: (_name: string, tell: () => void) => {
        h.toApp = tell;
        h.watching += 1;
        return { remove: () => (h.watching -= 1) };
      },
    },
  }),
}));
vi.mock('react-native', phone.reactNative);
vi.mock('../../mobile/node_modules/react-native', phone.reactNative);
vi.mock('../../mobile/i18n', () => ({ default: { t: (key: string) => key, language: 'de' } }));
vi.mock('../../mobile/modules/cal-ffi', () => ({
  default: {},
}));
vi.mock('../../mobile/src/settings/language', () => ({
  readLanguageChoice: async () => 'system',
  applyLanguageChoice: async () => {},
}));
vi.mock('../../mobile/src/state/appLockContext', () => ({ useAppLockLocked: () => h.locked }));
vi.mock('../../mobile/src/state/whenAlertCanShow', () => ({ whenAlertCanShow: async () => false }));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));
const storage = vi.hoisted(() => () => {
  const kept = new Map<string, string>();
  const getItem = async (key: string) => kept.get(key) ?? null;
  const setItem = async (key: string, value: string) => {
    if (h.full) throw new Error('full');
    kept.set(key, value);
  };
  return { default: { getItem, setItem } };
});
vi.mock('@react-native-async-storage/async-storage', storage);

/** The host tells that the list is another. */
const changed = () => hostTold({ kind: 'pending_changes' });
const pass = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
async function start() {
  const { usePendingNews } = (await import(/* @vite-ignore */ PHONE_HOOK)) as {
    usePendingNews: () => void;
  };
  return renderHook(() => usePendingNews());
}

beforeEach(() => {
  installHost(
    hostThat({
      pending_news: ({ requested }): ToldNews => {
        h.asked += 1;
        h.requested = requested;
        return {
          said: h.news.splice(0).flatMap(words),
          urgent: false,
          refused_requests: h.refused.splice(0).map((item) => ({ item, said: words(`${item} ging nicht.`) })),
          requests_over: h.over.splice(0),
        };
      },
    }),
  );
  vi.useFakeTimers();
});
afterEach(async () => {
  // Nothing stays held for the next test.
  for (const [text] of h.said) h.finished(text);
  await pass(0);
  vi.useRealTimers();
  Object.assign(h, { locked: false, asked: 0, watching: 0, full: false });
  Object.assign(h, { news: [], refused: [], over: [], requested: [], said: [], alerts: [] });
  h.app.currentState = 'active';
});

describe('the news of the changes that waited, on the phone', () => {
  it('shows in an alert what was asked of Siri and turned away', async () => {
    const { noteRequest } = (await import(/* @vite-ignore */ PHONE_NOTICE)) as {
      noteRequest: (asked: string, made: { id: string; pending?: unknown }) => void;
    };
    noteRequest('event', { id: 'Zahnarzt', pending: 'not_sent' });
    noteRequest('task', { id: 'Milch', pending: 'not_saved' });
    noteRequest('task', { id: 'Brot', pending: 'not_sent' });
    // It arrived at once: nothing becomes of it any more.
    noteRequest('task', { id: 'Eier' });
    h.news.push('Brot ist da.');
    Object.assign(h, { refused: ['Milch'], over: ['Milch', 'Brot'] });
    await start();
    await pass(2_000);
    expect(h.requested).toEqual([
      { item: 'Zahnarzt', of: 'event' },
      { item: 'Milch', of: 'task' },
      { item: 'Brot', of: 'task' },
    ]);
    // Everything else is said as ever, and heard whole before the alert opens.
    expect(h.said.map(([said]) => said)).toEqual(['Brot ist da.']);
    expect(h.alerts).toEqual([]);
    h.finished('Brot ist da.');
    await pass(0);
    expect(h.alerts).toEqual(['Milch ging nicht.']);

    // What is over is not asked about again. Where nothing can be kept for an alert, it is
    // said, before the rest.
    h.full = true;
    h.news.push('Tee ist da.');
    Object.assign(h, { refused: ['Zahnarzt'], over: ['Zahnarzt'] });
    changed();
    await pass(2_000);
    expect(h.requested).toEqual([{ item: 'Zahnarzt', of: 'event' }]);
    expect(h.said.at(-1)?.[0]).toBe('Zahnarzt ging nicht. Tee ist da.');
    expect(h.alerts).toHaveLength(1);
  });

  it('collects what arrives one after the other, queued behind what is being said', async () => {
    const hook = await start();
    await pass(2_000);
    expect(h.said).toEqual([]);
    h.news.push('Milch ist da.');
    changed();
    await pass(1_000);
    h.news.push('Brot ist da.');
    changed();
    await pass(2_000);
    expect(h.said).toEqual([['Milch ist da. Brot ist da.', { queue: true }]]);
    hook.unmount();
    expect(h.watching).toBe(0);
    const { asked } = h;
    changed();
    await pass(2_000);
    expect(h.asked, 'nobody listens any more').toBe(asked);
  });

  it('is heard whole: what a refresh says waits until VoiceOver is through with it', async () => {
    const { announceAround, whenNothingHeld } = (await import(
      /* @vite-ignore */ PHONE_SPEECH
    )) as { announceAround: (message: string) => void; whenNothingHeld: () => Promise<void> };
    const over = vi.fn();
    await whenNothingHeld().then(over);
    expect(over).toHaveBeenCalledTimes(1);
    h.news.push('Milch ist da.');
    await start();
    await pass(2_000);
    const text = 'Milch ist da.';
    expect(h.said).toEqual([[text, { queue: true }]]);
    announceAround('Refreshed.');
    expect(h.said.at(-1)).toEqual(['Refreshed.', { queue: true }]);
    void whenNothingHeld().then(over);
    await pass(0);
    expect(over).toHaveBeenCalledTimes(1);
    h.finished(text);
    await pass(0);
    expect(over).toHaveBeenCalledTimes(2);
    announceAround('Refreshed.');
    expect(h.said.at(-1)).toEqual(['Refreshed.', undefined]);
  });

  it('waits while the app is in the background', async () => {
    h.app.currentState = 'background';
    h.news.push('Milch fragt.');
    await start();
    changed();
    await pass(2_000);
    // Not even asked: what was asked for counts as told.
    expect(h.asked).toBe(0);
    h.app.currentState = 'active';
    h.toApp();
    await pass(2_000);
    expect(h.said).toEqual([['Milch fragt.', { queue: true }]]);
  });

  it('waits behind the lock, which would let titles through', async () => {
    h.locked = true;
    h.news.push('Milch ging nicht.');
    const hook = await start();
    await pass(2_000);
    expect(h.asked).toBe(0);
    h.locked = false;
    hook.rerender();
    await pass(2_000);
    expect(h.said).toEqual([['Milch ging nicht.', { queue: true }]]);
  });
});
