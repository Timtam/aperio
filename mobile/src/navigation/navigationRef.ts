import { CommonActions, createNavigationContainerRef } from '@react-navigation/native';
import { Platform } from 'react-native';

import { newTapToken } from './importRouteId';
import { onRestoredTab } from './restoredTab';
import { sheetAgain, type ShownSheet } from './sheetAgain';
import type { RootStackParamList, RootTabParamList } from './types';

/**
 * App-level navigation ref — lets components mounted INSIDE the
 * `NavigationContainer` but OUTSIDE any navigator (e.g. the day-start review
 * modal, which overlays whatever tab is focused) drive navigation. Such
 * components have no navigator context, so `useNavigation()` would throw; the
 * container ref is the supported escape hatch.
 *
 * Attached to the `NavigationContainer` in App.tsx.
 */
export const navigationRef = createNavigationContainerRef<RootStackParamList>();

/**
 * Navigate from outside a navigator to a screen NESTED inside a specific tab's
 * stack — `navigate(tab, { screen, params })`. A bare
 * `navigationRef.navigate('TaskEditor', …)` resolves through whichever focused
 * stack registers `TaskEditor`, but fails (unhandled) when the focused tab's
 * stack does NOT register it (e.g. the Contacts stack has no TaskEditor). Targeting the owning tab explicitly opens
 * the screen regardless of which tab is focused.
 *
 * Typed against the tab list + the nested screen's params; dispatched via
 * `CommonActions.navigate` (the container ref's generic is the root stack, which
 * doesn't carry the tab keys, so the action is the type-clean way to express the
 * nested payload). A no-op until the container is mounted and ready, so an
 * early call can't throw.
 *
 * `initial: false` is what keeps the tab's own first screen under the one
 * opened. The tabs mount lazily: a tab not yet shown this session builds its
 * stack from the nested payload alone, and without the flag that stack held
 * the editor and nothing else — Cancel and Save had nowhere to go back to, and
 * the saved navigation state brought the stuck editor back at the next launch.
 */
export function navigateNested<ScreenName extends keyof RootStackParamList>(
  tab: keyof RootTabParamList,
  screen: ScreenName,
  params: RootStackParamList[ScreenName],
): void {
  if (!navigationRef.isReady()) return;
  // `getRootState` leaves out what a tab holds that is not mounted.
  const mounted = navigationRef.getRootState();
  const restored = onRestoredTab(navigationRef.getState(), mounted, tab, { name: screen, params });
  if (restored != null) navigationRef.resetRoot(restored);
  else navigationRef.dispatch(CommonActions.navigate(tab, { screen, params, initial: false }));
}

/** The list of the pending changes a tap opened last. */
let shownSheet: ShownSheet | null = null;

/** Open the list of the pending changes over whatever is open. One that is open
 *  still comes to the front ({@link sheetAgain}). */
export function openPendingChanges(): void {
  if (!navigationRef.isReady()) return;
  const at = ['SettingsTab', 'PendingChangesSheet'] as const;
  const mounted = navigationRef.getRootState();
  const layered = Platform.OS === 'ios';
  const noted = navigationRef.getState();
  shownSheet = sheetAgain(noted, mounted, ...at, newTapToken(), shownSheet, layered);
  navigateNested(...at, shownSheet.params);
}

/** Until the navigation can take a screen: at once once it is up, a moment
 *  when what asks (a shared file, a tapped notification) started the app. */
export async function whenNavigationReady(): Promise<void> {
  for (let tries = 0; tries < 100 && !navigationRef.isReady(); tries += 1) {
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}
