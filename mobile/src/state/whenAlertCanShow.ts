import { AppState } from 'react-native';

import {
  isAppLockCoverVisible,
  isAppLockEngaged,
  whenAppLockCoverGone,
  whenAppLockReleased,
} from './appLock';

/** The pause after the lock's cover went before an alert opens: the cover's
 *  closing moves the screen reader's focus, and the alert's own reading
 *  would be cut off by it (as after AppLockGate elsewhere). */
export const AFTER_COVER_MS = 400;
/** The pause before looking again when the app left the front meanwhile. */
const RETRY_MS = 50;

const delay = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Settles once the app is in front. */
function whenAppActive(): Promise<void> {
  if (AppState.currentState === 'active') return Promise.resolve();
  return new Promise((resolve) => {
    const sub = AppState.addEventListener('change', (state) => {
      if (state !== 'active') return;
      sub.remove();
      resolve();
    });
  });
}

/**
 * Settles once a system alert that opens by itself (a notice, not an answer
 * to a tap) may open, or a late answer may be said: the app in front, unlocked, and the lock's cover gone.
 * A system alert has a window of its own above everything, the cover
 * included, so one opened under the cover would show its words before the
 * unlock; and one opened while the app is in the background has no scene to
 * show in on iOS and is lost. All of it is looked at again after the pause,
 * since the app may have left the front during it. Answers whether that took
 * a wait: the system has its own to say then, as you come back.
 */
export async function whenAlertCanShow(): Promise<boolean> {
  let waited = false;
  for (;;) {
    waited ||= AppState.currentState !== 'active';
    // Read before the return to the front clears it: the lock's gate takes
    // the cover down in an effect, a task after this one.
    const coveredBefore = isAppLockCoverVisible();
    await whenAppActive();
    const covered = coveredBefore || isAppLockCoverVisible();
    // The lock engages from its own listener of the same return, which was
    // registered first and has run by now.
    const locked = await whenAppLockReleased();
    await whenAppLockCoverGone();
    waited ||= locked || covered;
    if (locked || covered) await delay(AFTER_COVER_MS);
    if (AppState.currentState === 'active' && !isAppLockEngaged() && !isAppLockCoverVisible()) {
      return waited;
    }
    await delay(RETRY_MS);
  }
}
