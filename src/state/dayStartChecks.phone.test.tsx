import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

import '../api/host';
import type { DayBegun } from '@aperio/shared';
import { dayBegun } from '@aperio/shared/testing/dayStart';
import { words } from '@aperio/shared/testing/removals';

/** Begins the day on the phone, where its review is on screen or held back: the phone has no
 *  test runner of its own. */

/** Through a path the type checker does not follow (see `useDuplicateEvent.phone.test.tsx`). */
const PATH = '../../mobile/src/state/useDayStartChecks';

const h = vi.hoisted(() => ({
  isDue: true,
  begins: async (): Promise<unknown> => null,
  calls: [] as [string, unknown][],
  today: '2026-10-18',
  isLocked: false,
  said: [] as string[],
  /** A sentence that must not be cut off. */
  held: null as Promise<void> | null,
  notified: [] as unknown[][],
  comesBack: () => {},
  requests: null as { open: () => void; close: () => void } | null,
  invalidateData: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (command: string, taken: unknown) => {
    h.calls.push([command, taken]);
    if (command === 'day_start_due') return h.isDue;
    // It is due once a day.
    h.isDue = false;
    return h.begins();
  },
}));
const native = vi.hoisted(() => () => ({
  AppState: {
    addEventListener: (_event: string, tell: (state: string) => void) => {
      h.comesBack = () => tell('active');
      return { remove: () => void (h.comesBack = () => {}) };
    },
  },
}));
vi.mock('react-native', native);
vi.mock('../../mobile/node_modules/react-native', native);
const translated = vi.hoisted(() => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t, i18n: { language: 'de' } }) };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);
vi.mock('@aperio/shared', async (original) => ({
  ...(await original<object>()),
  todayIsoKey: () => h.today,
}));
vi.mock('../../mobile/src/a11y/speechHold', () => ({
  announceAround: (message: string) => h.said.push(message),
  whenNothingHeld: () => h.held ?? Promise.resolve(),
}));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => {} }));
vi.mock('../../mobile/src/state/appLockContext', () => ({ useAppLockLocked: () => h.isLocked }));
vi.mock('../../mobile/src/state/dayStartRequest', () => ({
  onDayStartReviewRequests: (requests: NonNullable<typeof h.requests>) => {
    h.requests = requests;
    return () => {};
  },
}));
vi.mock('../../mobile/src/state/deviceAccessGate', () => ({
  whenDeviceAccessSettled: async () => {},
}));
vi.mock('../../mobile/src/state/notify', () => ({
  notify: async (...said: unknown[]) => void h.notified.push(said),
}));
vi.mock('../../mobile/src/state/startupGate', () => ({
  whenStartupSettled: (_key: string, run: () => void) => run(),
}));
vi.mock('../../mobile/src/state/taskStoreContext', () => ({
  useTaskStore: () => ({ invalidateData: h.invalidateData }),
}));

interface Checks {
  review: { id: number; isOpen: boolean; lead: string };
  closeReview: () => void;
}
let useDayStartChecks: () => Checks;
beforeAll(async () => {
  ({ useDayStartChecks } = (await import(/* @vite-ignore */ PATH)) as {
    useDayStartChecks: () => Checks;
  });
});

const begins = (day: Partial<DayBegun>) => {
  h.begins = async () => dayBegun(day);
};
const begun = () => h.calls.filter(([command]) => command === 'begin_day').length;
const CHECKING = 'dialogs.dayStartReview.checking';

beforeEach(() => begins({}));
afterEach(() => {
  Object.assign(h, { isDue: true, today: '2026-10-18', isLocked: false, held: null });
  for (const list of [h.calls, h.said, h.notified]) list.length = 0;
  h.invalidateData.mockClear();
});

/** Everything that waits for nothing goes on. */
const settle = () => act(() => new Promise<void>((resolve) => void setTimeout(resolve, 0)));

async function onThePhone() {
  const view = renderHook(() => useDayStartChecks());
  await settle();
  return {
    review: () => view.result.current.review,
    async closes() {
      act(() => view.result.current.closeReview());
      await settle();
    },
    async locks(isLocked: boolean) {
      h.isLocked = isLocked;
      view.rerender();
      await settle();
    },
    async taps() {
      act(() => h.requests?.open());
      await settle();
    },
    async comesBack() {
      act(() => h.comesBack());
      await settle();
    },
  };
}

/** The day begins as far as the host, which is not done yet. */
async function whileItBegins(day: Partial<DayBegun>) {
  let finish = () => {};
  h.begins = () =>
    new Promise((resolve) => {
      finish = () => resolve(dayBegun(day));
    });
  const phone = await onThePhone();
  return {
    ...phone,
    async ends() {
      finish();
      await settle();
    },
  };
}

describe('the day on the phone', () => {
  it('begins at launch, and on a return to the app where it became due meanwhile', async () => {
    h.isDue = false;
    const { comesBack } = await onThePhone();
    expect([begun(), h.said]).toEqual([0, []]);
    h.isDue = true;
    await comesBack();
    expect(begun()).toBe(1);
    // The system rings for the days to come.
    expect(h.calls.at(-1)).toEqual([
      'begin_day',
      expect.objectContaining({ rings_ahead: true }),
    ]);
  });

  it('says that it looks, and then what it did', async () => {
    const { ends, review } = await whileItBegins({ said: words('Eine Aufgabe übernommen.') });
    expect(h.said).toEqual([CHECKING]);
    await ends();
    expect(h.said).toEqual([CHECKING, 'Eine Aufgabe übernommen.']);
    expect(h.invalidateData).toHaveBeenCalledOnce();
    expect(review().isOpen).toBe(false);
  });

  it('begins once, however long the accounts take to be read', async () => {
    const { comesBack, ends } = await whileItBegins({});
    h.isDue = true;
    await comesBack();
    expect(begun()).toBe(1);
    await ends();
  });

  it('is told by the system where the host says so', async () => {
    begins({ notice: { title: words('Erinnerungen'), body: words('Eine Aufgabe.') } });
    await onThePhone();
    expect(h.notified).toEqual([
      ['Erinnerungen', 'Eine Aufgabe.', 'day start', { kind: 'day_start' }],
    ]);
  });

  it('is asked about again where it could not begin', async () => {
    h.begins = () => Promise.reject(new Error('kaputt'));
    const { comesBack, review } = await onThePhone();
    h.isDue = true;
    begins({ opens: true });
    await comesBack();
    expect(review().isOpen).toBe(true);
  });
});

describe('a day that was left while it began', () => {
  it('begins once the app is back', async () => {
    // The host found nobody in front.
    const { ends, comesBack, review } = await whileItBegins({});
    h.isDue = true;
    await comesBack();
    expect(begun()).toBe(1);
    begins({ opens: true });
    await ends();
    expect(begun()).toBe(2);
    expect(review().isOpen).toBe(true);
  });
});

describe('the review of the day', () => {
  it('says itself what the start of the day did', async () => {
    begins({ said: words('Eine Aufgabe übernommen.'), opens: true });
    const { review } = await onThePhone();
    expect(review()).toMatchObject({ isOpen: true, lead: 'Eine Aufgabe übernommen.' });
    expect(h.said).toEqual([CHECKING]);
  });

  it('waits for a sentence that must not be cut off', async () => {
    let over = () => {};
    h.held = new Promise((resolve) => {
      over = resolve;
    });
    begins({ opens: true });
    const { review } = await onThePhone();
    expect(review().isOpen).toBe(false);
    over();
    await settle();
    expect(review().isOpen).toBe(true);
  });

  it('is another one each time it opens', async () => {
    begins({ said: words('Eine Aufgabe übernommen.'), opens: true });
    const { closes, review, taps } = await onThePhone();
    const { id } = review();
    await closes();
    // It keeps what it showed while it slides away.
    expect(review()).toEqual({ id, isOpen: false, lead: 'Eine Aufgabe übernommen.' });
    await taps();
    expect(review()).toEqual({ id: id + 1, isOpen: true, lead: '' });
  });

  it('reads again where it was left open into the next day', async () => {
    begins({ opens: true });
    const { comesBack, review } = await onThePhone();
    const { id } = review();
    h.isDue = true;
    begins({ said: words('Zwei Aufgaben übernommen.'), opens: true });
    await comesBack();
    expect(review()).toEqual({ id, isOpen: true, lead: '' });
    expect(h.said.at(-1)).toBe('Zwei Aufgaben übernommen.');
    expect(h.invalidateData).toHaveBeenCalled();
  });
});

describe('a tap on its notification', () => {
  it('opens the review also where the day has begun', async () => {
    h.isDue = false;
    const { review, taps } = await onThePhone();
    await taps();
    expect([review().isOpen, begun()]).toEqual([true, 0]);
  });

  it('opens it once the day has begun, with what that did', async () => {
    const { ends, review, taps } = await whileItBegins({ said: words('Verschoben.') });
    await taps();
    expect(review().isOpen).toBe(false);
    await ends();
    expect(review()).toMatchObject({ isOpen: true, lead: 'Verschoben.' });
  });

  it('is good for one opening', async () => {
    h.isDue = false;
    const { closes, comesBack, review, taps } = await onThePhone();
    await taps();
    await closes();
    await comesBack();
    expect(review().isOpen).toBe(false);
  });
});

describe('under the lock', () => {
  it('nothing begins until the unlock', async () => {
    h.isLocked = true;
    begins({ opens: true });
    const { comesBack, locks, review, taps } = await onThePhone();
    await comesBack();
    await taps();
    expect(h.calls).toEqual([]);
    await locks(false);
    expect(review().isOpen).toBe(true);
  });

  it('holds back what it did and opens, until the unlock', async () => {
    const { ends, locks, review } = await whileItBegins({
      said: words('Eine Aufgabe übernommen.'),
      opens: true,
    });
    await locks(true);
    await ends();
    expect([review().isOpen, h.said]).toEqual([false, [CHECKING]]);
    await locks(false);
    expect(review()).toMatchObject({ isOpen: true, lead: 'Eine Aufgabe übernommen.' });
    // Once.
    await locks(true);
    await locks(false);
    expect(h.said).toEqual([CHECKING]);
  });

  it('holds nothing back into another day', async () => {
    const { ends, locks, review } = await whileItBegins({ said: words('Gestern.'), opens: true });
    await locks(true);
    await ends();
    h.today = '2026-10-19';
    h.isDue = true;
    begins({ said: words('Heute.') });
    await locks(false);
    expect(review().isOpen).toBe(false);
    expect(h.said.at(-1)).toBe('Heute.');
    expect(h.said).not.toContain('Gestern.');
  });
});
