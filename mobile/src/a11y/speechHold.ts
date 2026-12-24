import { AccessibilityInfo, Platform } from 'react-native';

/**
 * A sentence that has to be heard whole, and the background cues that would
 * otherwise cut it off.
 *
 * An iOS announcement interrupts whatever VoiceOver is saying. The sentence
 * about the device calendars (after the start prompt, decision 166, the
 * account's "Allow access…", or a grant given in the settings) ends, on a
 * partial grant, with what holds the other store back — and the refresh cues
 * ("Externe Daten werden aktualisiert …", "… aktualisiert.") and the
 * refresh-errors warning arrive on their own clock, often in the middle of
 * it. While a sentence is held, those cues queue behind it instead.
 */
let held = 0;
/** Who waits for it to be over. */
let waiting: (() => void)[] = [];

/** After an OS alert or the lock's prompt the system's own screen-change speech
 *  comes first, and a sentence spoken at once is cut off (the AppLockGate
 *  pattern). */
const ANNOUNCE_DELAY_MS = 400;
/** Past this, stop waiting for VoiceOver to report the sentence finished. The
 *  longest (a partial grant with the other store's way back) takes a few
 *  seconds, but the clock also runs while speech queued ahead of it is said,
 *  such as the focus read-out after an OS alert. */
const SPEAK_CAP_MS = 20_000;

/**
 * Say `message` with the background cues queued behind it, and resolve once
 * VoiceOver has finished it (iOS reports that), or after a cap. Queued, so it
 * follows whatever is being said rather than cutting it off.
 *
 * Without a screen reader, and on Android, it resolves once the sentence is
 * handed over: only iOS reports a finished announcement, and TalkBack queues
 * announcements itself. Waiting there for a report that never comes only
 * held the caller for the whole cap.
 */
export async function sayWhole(message: string): Promise<void> {
  held += 1;
  try {
    const screenReader = await AccessibilityInfo.isScreenReaderEnabled().catch(() => false);
    await new Promise((resolve) => setTimeout(resolve, ANNOUNCE_DELAY_MS));
    if (!screenReader || Platform.OS !== 'ios') {
      AccessibilityInfo.announceForAccessibilityWithOptions(message, { queue: true });
      return;
    }
    await new Promise<void>((resolve) => {
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        clearTimeout(cap);
        subscription?.remove();
        resolve();
      };
      const subscription = AccessibilityInfo.addEventListener('announcementFinished', (event) => {
        if (event.announcement === message) finish();
      });
      const cap = setTimeout(finish, SPEAK_CAP_MS);
      AccessibilityInfo.announceForAccessibilityWithOptions(message, { queue: true });
    });
  } finally {
    held -= 1;
    if (held === 0) {
      for (const go of waiting) go();
      waiting = [];
    }
  }
}

/** Settles once no sentence is held: before something opens that takes the
 *  screen reader along and would cut it off. */
export function whenNothingHeld(): Promise<void> {
  if (held === 0) return Promise.resolve();
  return new Promise((resolve) => waiting.push(resolve));
}

/** Announce a background cue: interrupting as always, but queued behind a
 *  held sentence. */
export function announceAround(message: string): void {
  if (held > 0) {
    AccessibilityInfo.announceForAccessibilityWithOptions(message, { queue: true });
  } else {
    AccessibilityInfo.announceForAccessibility(message);
  }
}
