import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/**
 * A system alert that opens by itself on the phone (the close-only notice,
 * the contacts privacy notice) waits until the app is in front, unlocked and
 * the lock's cover gone, a moment longer after a cover, and looks again if
 * the app left the front during that moment (review of 2026-12-01). The
 * phone has no test runner of its own, so its module runs here, with React
 * Native's AppState and the app lock replaced.
 */

const { appState, lock } = vi.hoisted(() => {
  const listeners = new Set<(state: string) => void>();
  const appState = {
    currentState: 'active' as string,
    addEventListener: (_type: string, cb: (state: string) => void) => {
      listeners.add(cb);
      return { remove: () => listeners.delete(cb) };
    },
    goTo(state: string) {
      appState.currentState = state;
      [...listeners].forEach((cb) => cb(state));
    },
  };
  const waiting = { cover: [] as (() => void)[], released: [] as ((locked: boolean) => void)[] };
  const lock = {
    cover: false,
    engaged: false,
    setCover(value: boolean) {
      lock.cover = value;
      if (!value) waiting.cover.splice(0).forEach((resolve) => resolve());
    },
    setEngaged(value: boolean) {
      lock.engaged = value;
      if (!value) waiting.released.splice(0).forEach((resolve) => resolve(true));
    },
    whenCoverGone: () =>
      lock.cover ? new Promise<void>((resolve) => waiting.cover.push(resolve)) : Promise.resolve(),
    whenReleased: () =>
      lock.engaged
        ? new Promise<boolean>((resolve) => waiting.released.push(resolve))
        : Promise.resolve(false),
  };
  return { appState, lock };
});

vi.mock('react-native', () => ({ AppState: appState }));
vi.mock('../../mobile/src/state/appLock', () => ({
  isAppLockCoverVisible: () => lock.cover,
  isAppLockEngaged: () => lock.engaged,
  whenAppLockCoverGone: lock.whenCoverGone,
  whenAppLockReleased: lock.whenReleased,
}));

/** The phone's module, through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const MODULE = '../../mobile/src/state/whenAlertCanShow';
type AlertModule = { whenAlertCanShow: () => Promise<boolean>; AFTER_COVER_MS: number };

/** Whether the promise has settled, without waiting for it. */
function track(promise: Promise<boolean>) {
  const state = { done: false, waited: false };
  void promise.then((waited) => {
    state.done = true;
    state.waited = waited;
  });
  return state;
}

beforeEach(() => {
  vi.useFakeTimers();
  appState.currentState = 'active';
  lock.cover = false;
  lock.engaged = false;
});
afterEach(() => {
  vi.useRealTimers();
});

describe('when a system alert may open by itself', () => {
  it('opens at once with the app in front and no lock', async () => {
    const { whenAlertCanShow } = (await import(/* @vite-ignore */ MODULE)) as AlertModule;
    const ready = track(whenAlertCanShow());
    await vi.advanceTimersByTimeAsync(0);
    expect(ready).toEqual({ done: true, waited: false });
  });

  it('says that you came back, also without a lock', async () => {
    const { whenAlertCanShow } = (await import(/* @vite-ignore */ MODULE)) as AlertModule;
    appState.currentState = 'background';
    const ready = track(whenAlertCanShow());
    await vi.advanceTimersByTimeAsync(1000);
    appState.goTo('active');
    await vi.advanceTimersByTimeAsync(0);
    expect(ready).toEqual({ done: true, waited: true });
  });

  it('waits for the return to the front, and a moment more after the cover, even when the cover is gone first', async () => {
    const { whenAlertCanShow, AFTER_COVER_MS } = (await import(/* @vite-ignore */ MODULE)) as AlertModule;
    appState.currentState = 'background';
    lock.cover = true;
    const ready = track(whenAlertCanShow());
    await vi.advanceTimersByTimeAsync(1000);
    expect(ready.done).toBe(false);
    // The lock's gate takes the cover down before this module hears of the
    // return: the pause still follows.
    lock.setCover(false);
    appState.goTo('active');
    await vi.advanceTimersByTimeAsync(AFTER_COVER_MS - 1);
    expect(ready.done).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(ready.done).toBe(true);
  });

  it('waits for the unlock when the return locked the app', async () => {
    const { whenAlertCanShow, AFTER_COVER_MS } = (await import(/* @vite-ignore */ MODULE)) as AlertModule;
    appState.currentState = 'background';
    lock.cover = true;
    const ready = track(whenAlertCanShow());
    lock.setEngaged(true);
    appState.goTo('active');
    await vi.advanceTimersByTimeAsync(5000);
    expect(ready.done).toBe(false);
    lock.setEngaged(false);
    lock.setCover(false);
    await vi.advanceTimersByTimeAsync(AFTER_COVER_MS);
    expect(ready.done).toBe(true);
  });

  it('looks again when the app left the front during the pause', async () => {
    const { whenAlertCanShow, AFTER_COVER_MS } = (await import(/* @vite-ignore */ MODULE)) as AlertModule;
    appState.currentState = 'background';
    lock.cover = true;
    const ready = track(whenAlertCanShow());
    lock.setCover(false);
    appState.goTo('active');
    await vi.advanceTimersByTimeAsync(AFTER_COVER_MS / 2);
    // Gone again, under the cover, before the pause ended.
    lock.cover = true;
    appState.goTo('background');
    await vi.advanceTimersByTimeAsync(5000);
    expect(ready.done).toBe(false);
    lock.setCover(false);
    appState.goTo('active');
    await vi.advanceTimersByTimeAsync(AFTER_COVER_MS);
    expect(ready.done).toBe(true);
  });
});
