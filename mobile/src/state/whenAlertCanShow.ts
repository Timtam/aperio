import { AppState } from 'react-native';

import { isAppLockCoverVisible, whenAppLockCoverGone, whenAppLockReleased } from './appLock';

/** The pause after the lock's cover went before an alert opens: the cover's
 *  closing moves the screen reader's focus, and the alert's own reading
 *  would be cut off by it (as after AppLockGate elsewhere). */
const AFTER_COVER_MS = 400;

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
 * to a tap) may open: the app in front, unlocked, and the lock's cover gone.
 * A system alert has a window of its own above everything, the cover
 * included, so one opened under the cover would show its words before the
 * unlock; and one opened while the app is in the background has no scene to
 * show in on iOS and is lost.
 */
export async function whenAlertCanShow(): Promise<void> {
  await whenAppActive();
  // The lock engages from its own listener of the same return to the front:
  // one turn later, so it has.
  await delay(0);
  const covered = isAppLockCoverVisible();
  const locked = await whenAppLockReleased();
  await whenAppLockCoverGone();
  if (locked || covered) await delay(AFTER_COVER_MS);
}
