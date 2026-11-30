import { AccessibilityInfo, Platform } from 'react-native';

/**
 * Show a line that a live region carries (an error, a notice), and say it on
 * iOS. `accessibilityLiveRegion` makes TalkBack say the line and does nothing
 * on iOS, so VoiceOver is told here — each time, also when the line already
 * showed the same words (a second failed try). `said` is what is spoken where
 * it differs from what is shown.
 *
 * Where a path already says the line on both platforms, it keeps doing so and
 * does not take this as well: two announcements in a row on iOS cut the first
 * one off.
 */
export function showSaid(setLine: (text: string) => void, text: string, said = text): void {
  setLine(text);
  if (Platform.OS === 'ios' && said.length > 0) AccessibilityInfo.announceForAccessibility(said);
}
