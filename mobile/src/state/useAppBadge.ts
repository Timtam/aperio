import { useCallback, useEffect } from 'react';
import { AppState } from 'react-native';
import { setBadgeCountAsync } from 'expo-notifications';

import { hostCall, localTimeZone } from '@aperio/shared';

import { useCurrentDayKey } from '../hooks/useCurrentDayKey';
import { appBadgeEnabled, loadAppBadgePref, subscribeAppBadge } from './appBadge';
import { useCacheReload, whenPassSettled } from './cacheObserver';
import { subscribeCalendarChanged } from './calendarMutations';
import { whenStartupSettled } from './startupGate';
import { useTaskStore } from './taskStoreContext';

// The app-icon badge: how much is still ahead TODAY, as the core counts it
// (`left_today`): what today shows in the calendar and is not over, and the open
// tasks of the day, of every calendar and every list. Computed at the app root and
// pushed to the OS via expo-notifications.
//
// The badge needs notification permission (iOS); it piggybacks on the permission
// the reminders scheduler already requests — it never prompts on its own. With
// no permission, setBadgeCountAsync is a silent no-op.

// One compute at a time. A trigger that arrives mid-compute sets `rerun` so the
// guard loops once more with fresh data instead of DROPPING the update — every
// run carries fresh counts (unlike the day-start fire-marker, where a dropped
// run is a safe idempotent no-op), so a dropped run genuinely loses the latest
// state. The load-bearing case: a toggle-off that races an in-flight compute
// would otherwise leave the badge stuck non-zero.
let inFlight = false;
let rerun = false;

async function runBadge(): Promise<void> {
  if (inFlight) {
    rerun = true;
    return;
  }
  inFlight = true;
  try {
    do {
      rerun = false;
      try {
        const count = appBadgeEnabled()
          ? await hostCall('left_today', { device: localTimeZone() })
          : 0;
        await setBadgeCountAsync(count);
      } catch {
        // Best-effort — a bridge hiccup or a denied permission must never crash
        // the app shell; the badge keeps its last value. Loop again if a newer
        // trigger arrived during the failed pass.
      }
    } while (rerun);
  } finally {
    inFlight = false;
  }
}

/** The badge's compute, or, while an external refresh pass runs, one compute
 *  when it ends: nobody sees the icon while the app is open, and every flush
 *  of the pass would otherwise read today's whole catalog again. Stable, so
 *  any number of triggers during the pass come to one compute. */
const runBadgeNow = (): void => void runBadge();
const runBadgeWhenSettled = (): void => whenPassSettled(runBadgeNow);

/**
 * Mount ONCE inside the TaskStore provider (it reads dataVersion). Keeps the
 * app-icon badge in sync with today's load: recomputes on local task mutation,
 * local event write, background-cache refresh, foreground-resume (time advanced
 * / day rolled), the local-midnight flip, and the device-local toggle.
 */
export function useAppBadge(): void {
  const { dataVersion } = useTaskStore();
  const dayKey = useCurrentDayKey();

  // Every trigger routes through the startup gate: during the launch
  // window the (many) mount + cache-flush triggers collapse into ONE
  // deferred compute, so the badge's full-catalog fan-out doesn't compete
  // with the visible screen's first reads. Once the gate is open this is a
  // plain pass-through — to the end of a running refresh pass, if any.
  const recompute = useCallback(() => {
    whenStartupSettled('appBadge', runBadgeWhenSettled);
  }, []);

  // Load the stored toggle on mount, then recompute; and recompute whenever the
  // toggle flips in Settings (subscribeAppBadge fires on persist).
  useEffect(() => {
    void loadAppBadgePref().then(() => recompute());
    return subscribeAppBadge(recompute);
  }, [recompute]);

  // Local task mutation (dataVersion) + midnight rollover (dayKey) re-evaluate.
  useEffect(() => {
    recompute();
  }, [dataVersion, dayKey, recompute]);

  // Foreground-resume: time has advanced (events may have ended; the day may
  // have rolled while backgrounded). iOS suspends background JS, so this is the
  // moment the badge the user sees on the icon gets refreshed.
  useEffect(() => {
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'active') recompute();
    });
    return () => sub.remove();
  }, [recompute]);

  // Local EVENT writes (the task store's dataVersion doesn't cover the event
  // editor / delete paths) + external-cache warm passes (fresh tasks / events).
  useEffect(() => subscribeCalendarChanged(recompute), [recompute]);
  useCacheReload('tasks', recompute);
  useCacheReload('calendar', recompute);
}
