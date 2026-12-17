import { AccessibilityInfo, Platform } from 'react-native';

/**
 * Show a line that a live region carries (an error, a notice), and say it on
 * iOS. `accessibilityLiveRegion` makes TalkBack say the line and does nothing
 * on iOS, so VoiceOver is told here — each time, also when the line already
 * showed the same words (a second failed try). `said` is what is spoken where
 * it differs from what is shown. `queued` waits for what VoiceOver is saying,
 * for a line set while a dialog moves the focus as it opens.
 *
 * Where a path already says the line on both platforms, it keeps doing so and
 * does not take this as well: two announcements in a row on iOS cut the first
 * one off. Where the focus moves right after, the sentence is said after the
 * focus move instead (queued), or the focus' read-out cuts it off.
 */
export function showSaid(
  setLine: (text: string) => void,
  text: string,
  said = text,
  queued = false,
): void {
  setLine(text);
  if (Platform.OS !== 'ios' || said.length === 0) return;
  if (queued) {
    AccessibilityInfo.announceForAccessibilityWithOptions(said, { queue: true });
  } else {
    AccessibilityInfo.announceForAccessibility(said);
  }
}

/** How long after a focus move a sentence waits: until VoiceOver has begun
 *  reading the element it moved to, as the zone picker's sentence does
 *  (`ZONE_SAY_DELAY_MS`). `setAccessibilityFocus` moves the focus only on a
 *  later turn of the main queue, so a sentence queued in the same tick found
 *  nothing to wait behind, and the read-out cut it off. */
export const FOCUS_SAY_DELAY_MS = 400;

/**
 * Say `text` on iOS once the focus move just asked for has begun its
 * read-out, queued behind it. TalkBack hears the error line's live region.
 * Returns a function that drops the sentence if it is not said yet (the
 * screen was left, or opened again).
 */
export function sayAfterFocusMove(text: string): () => void {
  if (Platform.OS !== 'ios' || text.length === 0) return () => {};
  const timer = setTimeout(() => {
    AccessibilityInfo.announceForAccessibilityWithOptions(text, { queue: true });
  }, FOCUS_SAY_DELAY_MS);
  return () => clearTimeout(timer);
}

/**
 * Say `text` on both platforms once the focus move just asked for has begun
 * its read-out, queued behind it: for a focus move with no live region to
 * carry the sentence on Android (a jump onto a row). Returns a function that
 * drops the sentence if it is not said yet.
 */
export function sayAfterFocusMoveEverywhere(text: string): () => void {
  if (text.length === 0) return () => {};
  const timer = setTimeout(() => {
    AccessibilityInfo.announceForAccessibilityWithOptions(text, { queue: true });
  }, FOCUS_SAY_DELAY_MS);
  return () => clearTimeout(timer);
}
