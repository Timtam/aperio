import { AccessibilityInfo, findNodeHandle, type TextInputInstance, type TextInstance } from 'react-native';

/** Moves the screen reader's cursor onto a line or a field. */
export function landOn(line: TextInstance | TextInputInstance | null): void {
  const tag = line ? findNodeHandle(line) : null;
  if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
}

/** The same a frame later, once what just changed is drawn, so that it reads the new text. */
export function landSoonOn(line: { current: TextInstance | TextInputInstance | null }): void {
  requestAnimationFrame(() => landOn(line.current));
}
