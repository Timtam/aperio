// @vitest-environment node
// Node, not jsdom: see `backgroundRoundLanguage.phone.test.ts`. So React does not
// run here either; the hook's effects are run by hand.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/**
 * What the phone does with the changes that wait once it is not in front
 * (`mobile/src/state/pendingNotice.ts`; DESIGN-write-operations.md, F14 and
 * E15): it sends what it can, and a notification says what is left. The phone
 * has no test runner of its own, so its hook runs here.
 */

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_NOTICE = '../../mobile/src/state/pendingNotice';

interface Left {
  waiting: string[];
  questions: string[];
  failed: string[];
  signIn: string[];
  goesNow: boolean;
}
const NOTHING: Left = { waiting: [], questions: [], failed: [], signIn: [], goesNow: false };

const h = vi.hoisted(() => ({
  os: 'ios',
  app: 'active',
  toApp: (() => {}) as (state: string) => void,
  changed: (() => {}) as () => void,
  watching: 0,
  /** The hook's effects, in order, and which of them its next render comes to. */
  effects: [] as { deps: unknown[]; end: void | (() => void) }[],
  next: 0,
  /** The app lock covers the app, and it holds. */
  locked: false,
  engaged: false,
  granted: true,
  /** A sheet of the system's own is over the app. */
  sheet: false,
  /** How often background time is held. */
  held: 0,
  left: {} as unknown,
  /** What the module and the system were asked, in order. */
  calls: [] as string[],
  /** The notification the system shows. */
  shown: null as null | { title: string; body: string; loud: boolean; data: unknown },
  sending: null as null | Promise<void>,
  store: new Map<string, string>(),
}));
const phone = vi.hoisted(() => ({
  react: () => ({
    useEffect: (run: () => void | (() => void), deps: unknown[]) => {
      const last = h.effects[h.next];
      if (!last || deps.some((dep, at) => dep !== last.deps[at])) {
        last?.end?.();
        h.effects[h.next] = { deps, end: run() };
      }
      h.next += 1;
    },
  }),
  reactNative: () => ({
    Platform: {
      get OS() {
        return h.os;
      },
    },
    AppState: {
      get currentState() {
        return h.app;
      },
      addEventListener: (_name: string, tell: (state: string) => void) => {
        h.toApp = tell;
        h.watching += 1;
        return { remove: () => (h.watching -= 1) };
      },
    },
  }),
  storage: () => ({
    default: {
      getItem: async (key: string) => h.store.get(key) ?? null,
      setItem: async (key: string, value: string) => void h.store.set(key, value),
    },
  }),
  notifications: () => ({
    AndroidImportance: { DEFAULT: 3 },
    getPermissionsAsync: async () => ({ granted: h.granted }),
    requestPermissionsAsync: async () => {
      throw new Error('nobody asks from the background');
    },
    setNotificationChannelAsync: async (id: string) => void h.calls.push(`channel ${id}`),
    getPresentedNotificationsAsync: async () =>
      h.shown ? [{ request: { identifier: 'aperio.pending-changes' } }] : [],
    dismissNotificationAsync: async () => {
      h.calls.push('dismiss');
      h.shown = null;
    },
    scheduleNotificationAsync: async (request: {
      content: { title: string; body: string; sound: unknown; data: unknown };
    }) => {
      const { title, body, sound, data } = request.content;
      if (h.os === 'ios') expect(h.held, 'iOS stops an app without it').toBeGreaterThan(0);
      h.calls.push('notify');
      h.shown = { title, body, loud: sound === 'default', data };
    },
  }),
}));
vi.mock('react', phone.react);
vi.mock('../../mobile/node_modules/react', phone.react);
vi.mock('react-native', phone.reactNative);
vi.mock('../../mobile/node_modules/react-native', phone.reactNative);
vi.mock('@react-native-async-storage/async-storage', phone.storage);
vi.mock('../../mobile/node_modules/@react-native-async-storage/async-storage', phone.storage);
vi.mock('expo-notifications', phone.notifications);
vi.mock('../../mobile/node_modules/expo-notifications', phone.notifications);
vi.mock('../../mobile/i18n', () => ({
  default: {
    t: (key: string, values?: { count?: number }) =>
      [key.replace('pendingChanges.', ''), values?.count].filter((part) => part != null).join(' '),
  },
}));
vi.mock('../../mobile/src/state/appLock', () => ({
  isAppLockEngaged: () => h.engaged,
  isAuthenticating: () => h.sheet,
  isOsSheetOpen: () => false,
}));
vi.mock('../../mobile/src/state/appLockContext', () => ({ useAppLockLocked: () => h.locked }));
vi.mock('../../mobile/src/api/logs', () => ({
  logLine: async (_level: string, line: string) => void h.calls.push(line),
}));
vi.mock('../../mobile/modules/cal-ffi', () => ({
  default: {
    addListener: (_name: string, tell: () => void) => {
      h.changed = tell;
      h.watching += 1;
      return { remove: () => (h.watching -= 1) };
    },
    holdBackgroundTime: () => {
      h.held += 1;
      return 7;
    },
    releaseBackgroundTime: () => void (h.held -= 1),
    sendPendingWithin: async (ms: number) => {
      h.calls.push(`send ${ms}`);
      expect(h.held, 'iOS stops an app without it').toBeGreaterThan(0);
      await h.sending;
      return h.left;
    },
    pendingLeft: async () => h.left,
    planPendingSend: async (anew: boolean) => {
      h.calls.push(anew ? 'plan anew' : 'plan');
      return h.left;
    },
  },
}));

const settled = () => new Promise((done) => setTimeout(done, 0));
const render = () => {
  h.next = 0;
  module.usePendingInBackground();
};
/** The app is locked or unlocked. */
const locks = async (locked: boolean) => {
  Object.assign(h, { locked, engaged: locked });
  render();
  await settled();
};
/** The app goes to `state`, and what that starts is over. */
const goes = async (state: string) => {
  h.app = state;
  h.toApp(state);
  await settled();
};

let module: {
  usePendingInBackground: () => void;
  noticePendingAfterRound: () => Promise<void>;
  isPendingNotice: (data: unknown) => boolean;
};

beforeEach(async () => {
  Object.assign(h, {
    os: 'ios',
    app: 'active',
    granted: true,
    sheet: false,
    locked: false,
    engaged: false,
    effects: [],
    held: 0,
    left: NOTHING,
    shown: null,
    sending: null,
  });
  h.store.clear();
  vi.resetModules();
  module = await import(PHONE_NOTICE);
  render();
  await settled();
  h.calls = [];
});

afterEach(() => {
  h.effects.forEach(({ end }) => end?.());
  expect(h.watching).toBe(0);
  expect(h.held).toBe(0);
});

describe('an iPhone that is left', () => {
  it('sends what waits and says what is left', async () => {
    h.left = { ...NOTHING, waiting: ['a', 'b'], failed: ['c'], goesNow: false };
    await goes('background');
    expect(h.calls).toEqual(['send 20000', 'notify']);
    expect(h.shown).toMatchObject({
      title: 'title',
      body: 'status.failed 1 left 2',
      loud: true,
    });
    expect(module.isPendingNotice(h.shown?.data)).toBe(true);

    // Back in Aperio it is gone.
    await goes('active');
    expect(h.shown).toBeNull();
  });

  it('says nothing once everything arrived', async () => {
    await goes('background');
    expect(h.calls).toEqual(['send 20000', 'dismiss']);
  });

  it('makes no sound for what it said the last time', async () => {
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('background');
    await goes('active');
    await goes('background');
    expect(h.shown).toMatchObject({ body: 'left 1', loud: false });
    h.left = { ...NOTHING, waiting: ['a', 'b'] };
    await goes('active');
    await goes('background');
    expect(h.shown).toMatchObject({ body: 'left 2', loud: true });
  });

  it('says nothing where notifications are not allowed, and does not ask', async () => {
    h.granted = false;
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('background');
    expect(h.calls).toEqual(['send 20000']);
    // Allowed later, it is new.
    h.granted = true;
    await goes('active');
    await goes('background');
    expect(h.shown).toMatchObject({ loud: true });
  });

  it('says nothing to someone who is back', async () => {
    let arrive = () => {};
    h.sending = new Promise((done) => (arrive = done));
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('background');
    await goes('active');
    arrive();
    await settled();
    expect(h.calls).toEqual(['send 20000', 'dismiss']);
  });

  it('gives the time back where sending fails, and goes on after it', async () => {
    h.sending = Promise.reject(new Error('locked'));
    await goes('background');
    expect(h.calls).toEqual([
      'send 20000',
      'pending changes in the background: locked',
    ]);
    h.sending = null;
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('active');
    await goes('background');
    expect(h.shown).toMatchObject({ body: 'left 1' });
  });

  it('leaves what a round could not send to the one said as it was left', async () => {
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('background');
    h.calls = [];
    await module.noticePendingAfterRound();
    expect(h.calls).toEqual([]);
    h.left = { ...NOTHING, waiting: ['a'], questions: ['b'] };
    await module.noticePendingAfterRound();
    expect(h.shown).toMatchObject({ body: 'status.question 1 left 1', loud: true });
    h.left = NOTHING;
    await module.noticePendingAfterRound();
    expect(h.shown).toBeNull();
  });

  it('says anew of a change it counted that it stands elsewhere now', async () => {
    h.left = { ...NOTHING, waiting: ['a', 'b', 'c'] };
    await goes('background');
    h.left = { ...NOTHING, waiting: ['b', 'c'], failed: ['a'] };
    await module.noticePendingAfterRound();
    expect(h.shown).toMatchObject({ body: 'status.failed 1 left 2', loud: true });
    h.left = { ...NOTHING, waiting: ['c'], failed: ['a'], signIn: ['b'] };
    await module.noticePendingAfterRound();
    expect(h.shown).toMatchObject({ body: 'status.failed 1 status.signIn 1 left 1', loud: true });
  });

  it('puts right without a sound what it said once part of it arrived', async () => {
    h.left = { ...NOTHING, waiting: ['a', 'b', 'c'] };
    await goes('background');
    h.left = { ...NOTHING, waiting: ['b', 'c'] };
    await module.noticePendingAfterRound();
    expect(h.shown).toMatchObject({ body: 'left 2', loud: false });
    // Swiped away, it stays away.
    h.shown = null;
    h.left = { ...NOTHING, waiting: ['c'] };
    await module.noticePendingAfterRound();
    expect(h.shown).toBeNull();
  });

  it('says of a save that takes longer than the time to leave that it waits', async () => {
    h.left = { ...NOTHING, goesNow: true };
    await goes('background');
    expect(h.shown).toBeNull();
    h.left = { ...NOTHING, waiting: ['a'], goesNow: false };
    h.changed();
    await settled();
    expect(h.shown).toMatchObject({ body: 'left 1', loud: true });
  });

  it('stands where the app was left again before it went', async () => {
    let arrive = () => {};
    h.sending = new Promise((done) => (arrive = done));
    h.left = { ...NOTHING, failed: ['a'] };
    await goes('background');
    await goes('active');
    await goes('background');
    arrive();
    await settled();
    expect(h.shown).toMatchObject({ body: 'status.failed 1' });
    expect(h.calls).not.toContain('dismiss');
  });

  it('comes back without a sound where Aperio did not get to say it', async () => {
    h.left = { ...NOTHING, failed: ['a'] };
    await goes('background');
    // Opened for a moment, and left.
    await goes('active');
    expect(h.shown).toBeNull();
    await goes('background');
    expect(h.shown).toMatchObject({ body: 'status.failed 1', loud: false });
  });

  it('stands until Aperio is unlocked', async () => {
    h.left = { ...NOTHING, failed: ['a'] };
    await goes('background');
    await locks(true);
    await goes('active');
    expect(h.shown).toMatchObject({ body: 'status.failed 1' });
    await locks(false);
    expect(h.shown).toBeNull();
  });

  it('is left although it still asks for the code', async () => {
    h.sheet = true;
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('background');
    expect(h.calls).toEqual(['send 20000', 'notify']);
  });
});

describe('an Android phone that is left', () => {
  beforeEach(() => void (h.os = 'android'));

  it('has a job send what waits, and says nothing of it', async () => {
    h.left = { ...NOTHING, waiting: ['a'], goesNow: true };
    await goes('background');
    expect(h.calls).toEqual(['plan anew', 'dismiss']);
    await module.noticePendingAfterRound();
    expect(h.shown).toBeNull();
  });

  it('says what it cannot send before you signed in again', async () => {
    h.left = { ...NOTHING, waiting: ['b'], signIn: ['a'], goesNow: true };
    await goes('background');
    expect(h.shown).toMatchObject({ body: 'status.signIn 1', loud: true });
  });

  it('is not left where the system asks for its code', async () => {
    h.left = { ...NOTHING, failed: ['a'] };
    h.sheet = true;
    await goes('background');
    expect(h.calls).toEqual([]);
  });

  it('says once what fails while it sends on', async () => {
    h.left = { ...NOTHING, waiting: ['a', 'b'], goesNow: true };
    await goes('background');
    h.left = { ...NOTHING, waiting: ['b'], failed: ['a'], goesNow: true };
    h.changed();
    await settled();
    expect(h.shown, 'the next one goes right now').toBeNull();
    h.left = { ...NOTHING, failed: ['a', 'b'] };
    h.changed();
    await settled();
    expect(h.calls).toEqual([
      'plan anew',
      'dismiss',
      'plan',
      'plan',
      'channel pending-changes',
      'notify',
    ]);
    expect(h.shown).toMatchObject({ body: 'status.failed 2', loud: true });
    h.changed();
    await settled();
    expect(h.calls.slice(6)).toEqual(['plan']);
  });

  it('says anew what failed again after you tried it anew', async () => {
    h.left = { ...NOTHING, failed: ['a'] };
    await goes('background');
    await goes('active');
    h.left = { ...NOTHING, waiting: ['a'] };
    await goes('background');
    expect(h.shown).toBeNull();
    h.left = { ...NOTHING, failed: ['a'] };
    await module.noticePendingAfterRound();
    expect(h.shown).toMatchObject({ body: 'status.failed 1', loud: true });
  });

  it('says nothing while it is in front', async () => {
    h.left = { ...NOTHING, failed: ['a'] };
    h.changed();
    await settled();
    expect(h.calls).toEqual([]);
  });
});

it('knows its own notification from any other', () => {
  expect(module.isPendingNotice({ dayStart: true })).toBe(false);
  expect(module.isPendingNotice(null)).toBe(false);
  expect(module.isPendingNotice(undefined)).toBe(false);
});
