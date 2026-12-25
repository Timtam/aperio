import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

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

const h = vi.hoisted(() => ({
  app: { currentState: 'active' },
  toApp: (() => {}) as () => void,
  changed: (() => {}) as () => void,
  watching: 0,
  locked: false,
  news: [] as unknown[],
  asked: 0,
  said: [] as [string, unknown][],
  finished: (() => {}) as (announcement: string) => void,
}));
const phone = vi.hoisted(() => ({
  reactNative: () => ({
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
vi.mock('../../mobile/i18n', () => ({
  default: {
    t: (key: string, values?: { title?: string; count?: number }) =>
      [key.replace('pendingChanges.news.', ''), values?.title ?? values?.count]
        .filter((part) => part != null)
        .join(' '),
  },
}));
vi.mock('../../mobile/modules/cal-ffi', () => ({
  default: {
    addListener: (_name: string, tell: () => void) => {
      h.changed = tell;
      h.watching += 1;
      return { remove: () => (h.watching -= 1) };
    },
    pendingNewsJson: async () => {
      h.asked += 1;
      return JSON.stringify(h.news.splice(0));
    },
  },
}));
vi.mock('../../mobile/src/settings/language', () => ({
  readLanguageChoice: async () => 'system',
  applyLanguageChoice: async () => {},
}));
vi.mock('../../mobile/src/state/appLockContext', () => ({ useAppLockLocked: () => h.locked }));

const news = (state: string, title: string) => ({
  id: title,
  account_id: 'google',
  account_name: null,
  kind: 'edit_task',
  state,
  title,
  occurrence: null,
  reason: null,
  back: [],
});
const pass = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
async function start() {
  const { usePendingNews } = (await import(/* @vite-ignore */ PHONE_HOOK)) as {
    usePendingNews: () => void;
  };
  return renderHook(() => usePendingNews());
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(async () => {
  // Nothing stays held for the next test.
  for (const [text] of h.said) h.finished(text);
  await pass(0);
  vi.useRealTimers();
  Object.assign(h, { locked: false, news: [], asked: 0, said: [], watching: 0 });
  h.app.currentState = 'active';
});

describe('the news of the changes that waited, on the phone', () => {
  it('collects what arrives one after the other, queued behind what is being said', async () => {
    const hook = await start();
    await pass(2_000);
    expect(h.said).toEqual([]);
    h.news.push(news('landed', 'Milch'));
    h.changed();
    await pass(1_000);
    h.news.push(news('landed', 'Brot'));
    h.changed();
    await pass(2_000);
    expect(h.said).toEqual([['landed.many 2', { queue: true }]]);
    hook.unmount();
    expect(h.watching).toBe(0);
  });

  it('is heard whole: what a refresh says waits until VoiceOver is through with it', async () => {
    const { announceAround, whenNothingHeld } = (await import(
      /* @vite-ignore */ PHONE_SPEECH
    )) as { announceAround: (message: string) => void; whenNothingHeld: () => Promise<void> };
    const over = vi.fn();
    await whenNothingHeld().then(over);
    expect(over).toHaveBeenCalledTimes(1);
    h.news.push(news('landed', 'Milch'));
    await start();
    await pass(2_000);
    const text = 'landed.edit Milch';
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
    h.news.push(news('question', 'Milch'));
    await start();
    h.changed();
    await pass(2_000);
    // Not even asked: what was asked for counts as told.
    expect(h.asked).toBe(0);
    h.app.currentState = 'active';
    h.toApp();
    await pass(2_000);
    expect(h.said).toEqual([['question.edit Milch where', { queue: true }]]);
  });

  it('waits behind the lock, which would let titles through', async () => {
    h.locked = true;
    h.news.push(news('refused', 'Milch'));
    const hook = await start();
    await pass(2_000);
    expect(h.asked).toBe(0);
    h.locked = false;
    hook.rerender();
    await pass(2_000);
    expect(h.said).toEqual([['refused.edit Milch where', { queue: true }]]);
  });
});
