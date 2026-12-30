import { useCallback, useEffect, useRef } from 'react';
import {
  AccessibilityInfo,
  findNodeHandle,
  type TextInputInstance,
  type TextInstance,
  type ViewInstance,
} from 'react-native';

import { sayAfterFocusMoveEverywhere } from './said';

type Spot = TextInstance | TextInputInstance | ViewInstance;

/** Moves the screen reader's cursor onto a line, a field or a button. */
export function landOn(spot: Spot | null): void {
  const tag = spot ? findNodeHandle(spot) : null;
  if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
}

/** The same a frame later, once what just changed is drawn, so that it reads the new text. */
export function landSoonOn(spot: { current: Spot | null }): void {
  requestAnimationFrame(() => landOn(spot.current));
}

/** The same, and what came of a choice made there behind its name. Nothing is said once the
 *  screen is gone. */
export function useLanding(): (spot: { current: Spot | null }, said?: string) => void {
  const drop = useRef(() => {});
  useEffect(() => () => drop.current(), []);
  return useCallback((spot, said = '') => {
    drop.current();
    landSoonOn(spot);
    drop.current = sayAfterFocusMoveEverywhere(said);
  }, []);
}
