import type { StepWriteWaitHost, WaitTexts } from './stepWriteWait';

// When the "please wait" alert opens and closes (src/components/
// StepWriteWaitHost.tsx renders nothing; the alert is the system's own,
// modules/wait-alert). Apart from the component, so a test can drive it.
//
// Its close settles only once the alert is gone. A close asked for before the
// alert has shown waits for that first, briefly, so a fast save never leaves
// it on screen. Neither opening nor closing happens under the app lock's
// cover: both wait for the cover to go, and what follows a close waits for an
// unlock. And what follows speaks only a moment after the alert is gone: the
// system moves the screen reader's focus back to the screen then, and a
// sentence said at the same moment was cut off.

/** How long a close waits for an alert that has not shown yet. */
export const SHOW_TIMEOUT_MS = 1000;
/** How long a close waits for the dismissal it asked for, at most: one the
 *  system never reports must not hold the save forever. */
export const DISMISS_TIMEOUT_MS = 2000;
/** The pause before what follows may speak, as after the lock's cover
 *  (AppLockGate): spoken at once, it loses the race against the focus move. */
export const ANNOUNCE_DELAY_MS = 400;

export interface NativeWaitDeps {
  /** Show the alert with these words (none: a series in steps); settles once
   *  it is on screen. */
  show: (texts: WaitTexts | undefined) => Promise<void>;
  /** Close it; settles once it is gone. */
  hide: () => Promise<void>;
  isCoverVisible: () => boolean;
  whenCoverGone: () => Promise<void>;
  /** Settles once the app is unlocked; true when it was locked. */
  whenReleased: () => Promise<boolean>;
  delay: (ms: number) => Promise<void>;
}

export function nativeWaitHost(deps: NativeWaitDeps): StepWriteWaitHost & {
  /** The host goes (its component unmounts): an alert it put up must not
   *  outlive it, with nothing left to close it, and one still waiting for
   *  the cover never opens. */
  dispose: () => void;
} {
  // Whether a write wants the alert, and whether it was put on screen: a
  // close can come before the cover let it open.
  let wanted = false;
  let presented = false;
  let shown: Promise<void> = Promise.resolve();

  return {
    open: (texts) => {
      wanted = true;
      let settle = () => {};
      shown = new Promise<void>((resolve) => {
        settle = resolve;
      });
      void deps.whenCoverGone().then(() => {
        if (!wanted) {
          settle();
          return;
        }
        presented = true;
        deps.show(texts).then(settle, settle);
      });
    },
    close: async () => {
      wanted = false;
      // The unlock lifts the lock before the cover goes, so a cover that was
      // up says by itself that what follows must wait a moment.
      const covered = deps.isCoverVisible();
      await deps.whenCoverGone();
      if (covered && !presented) await deps.delay(ANNOUNCE_DELAY_MS);
      if (presented) {
        presented = false;
        await Promise.race([shown, deps.delay(SHOW_TIMEOUT_MS)]);
        await Promise.race([deps.hide().catch(() => undefined), deps.delay(DISMISS_TIMEOUT_MS)]);
        await deps.delay(ANNOUNCE_DELAY_MS);
      }
      if (await deps.whenReleased()) await deps.delay(ANNOUNCE_DELAY_MS);
    },
    dispose: () => {
      wanted = false;
      if (!presented) return;
      presented = false;
      void deps.hide().catch(() => undefined);
    },
  };
}
