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
