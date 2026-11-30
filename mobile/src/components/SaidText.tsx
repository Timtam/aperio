import { useEffect, useRef, type ReactElement } from 'react';
import { AccessibilityInfo, Platform, Text, type TextProps } from 'react-native';

import { lineSpeech } from '../a11y/saidLine';

type SaidTextProps = Omit<TextProps, 'children' | 'accessibilityLiveRegion'> & {
  /** What the line shows and says. */
  children: string;
  /** `assertive` interrupts what the screen reader is saying, `polite` waits
   *  for it, as on a live region. */
  live?: 'assertive' | 'polite';
  /** Whether the text the line first shows is said. A line that appears
   *  because something happened says it; one that stands on the screen from
   *  its start (a status) says only its changes. */
  sayFirst?: boolean;
  /** A passing state shown but not said ("Searching …"): what comes after
   *  it is said, also when it reads as before (the same count again). */
  quiet?: boolean;
};

/**
 * A line worked out from what the screen holds (a status, a count, a hint)
 * and said when it changes. `accessibilityLiveRegion` makes TalkBack say it
 * and does nothing on iOS, so VoiceOver is told the same words here. A line
 * set where something happens (an error after a press) takes `showSaid`
 * (a11y/said.ts) instead: that is said again when the same words come back.
 */
export function SaidText({
  children,
  live = 'polite',
  sayFirst = false,
  quiet = false,
  ...rest
}: SaidTextProps): ReactElement {
  // The words last said, so a second run of the effect for the same words (a
  // remount under StrictMode, a new `live`) is quiet.
  const lastSaid = useRef<string | null>(sayFirst ? null : children);
  useEffect(() => {
    if (Platform.OS !== 'ios') return;
    const speech = lineSpeech(lastSaid.current, children, live, quiet);
    lastSaid.current = speech.last;
    if (speech.say == null) return;
    if (speech.queued) {
      AccessibilityInfo.announceForAccessibilityWithOptions(speech.say, { queue: true });
    } else {
      AccessibilityInfo.announceForAccessibility(speech.say);
    }
  }, [children, live, quiet]);
  return (
    <Text accessibilityRole="text" {...rest} accessibilityLiveRegion={live}>
      {children}
    </Text>
  );
}
