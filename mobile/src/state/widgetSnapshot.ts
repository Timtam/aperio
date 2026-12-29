import { useCallback, useEffect } from 'react';
import { AppState, Platform } from 'react-native';

import { hostCall, localTimeZone, type Calendar } from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';
import i18n from '../../i18n';
import { listCalendars } from '../api/calendar';
import { listTaskLists } from '../api/client';
import { useCurrentDayKey } from '../hooks/useCurrentDayKey';
import { getHiddenCalendars } from './calendarVisibility';
import { consumeQueuedActionsApplied, drainQueuedActions } from './queuedActions';
import { useCacheReload, useWhenPassSettled } from './cacheObserver';
import { subscribeCalendarChanged } from './calendarMutations';
import { whenStartupSettled } from './startupGate';
import { useTaskStore } from './taskStoreContext';
import { widgetFile } from './widgetFile';

// Keeps the home-screen widgets fed. The core says what comes next
// (`cal_core::upcoming`), the app adds the words in its own language and leaves
// both in the App Group as one small JSON document: a widget runs in a process of
// its own, long after this, and cannot ask.
//
// Deliberately built on the SAME triggers as the app-icon badge and the reminder
// scheduler: local mutation, external-cache refresh, foreground-resume, the
// midnight rollover, and the OS background-sync round. Those are exactly the
// moments the answer can have changed, and they are already proven to fire.
//
// Everything here is best-effort and silent. A widget is a convenience; a
// failure to refresh one must never be visible in the app.

/** How far ahead the snapshot reaches. The widget re-renders on the system's
 *  schedule long after this ran, so it needs enough future to answer "what is
 *  next" without the app — 7 days matches the reminder scheduler's horizon. */
const HORIZON_DAYS = 7;
/** Rows to carry. Well past what any widget family can show; the surplus is what
 *  lets the timeline advance through the day on its own. */
const MAX_ITEMS = 25;

/** The calendars and lists a Siri intent may offer. */
async function voicePickers(calendars: Calendar[], hidden: ReadonlySet<string>) {
  const lists = await listTaskLists();
  const named = ({ id, name }: { id: string; name: string }) => ({ id, name });
  return {
    // Writable only — offering a read-only calendar as an answer to "which
    // calendar?" is offering a request that cannot be carried out. Hidden ones
    // are left out too: hiding a calendar is an explicit "don't show me this",
    // and Siri reading it aloud as an option would contradict that.
    calendars: calendars.filter((c) => !c.read_only && !hidden.has(c.id)).map(named),
    // Every list that takes a task, shown or not, unlike calendars. The task
    // view's list selection is a focus control inside one screen, not a
    // statement about what exists.
    taskLists: lists.filter((l) => !l.read_only).map(named),
  };
}

// One pass at a time; a trigger arriving mid-pass sets `rerun` so the guard
// loops once more with fresh data rather than dropping the update. Same shape as
// the badge's guard, and load-bearing for the same reason: every pass carries a
// full result, so a dropped one genuinely loses the latest state.
let inFlight = false;
let rerun = false;

/** Drain anything the widget queued, then recompute and hand over the snapshot.
 *  Never throws.
 *
 *  Draining FIRST is the whole ordering: a tap the widget queued has to become a
 *  completed task before the snapshot is built, or the pass would helpfully
 *  write the task back out as still pending. */
export async function refreshWidgetSnapshot(): Promise<void> {
  if (inFlight) {
    rerun = true;
    return;
  }
  inFlight = true;
  try {
    do {
      rerun = false;
      try {
        await drainQueuedActions();
        const hidden = await getHiddenCalendars();
        const upcoming = await hostCall('upcoming_items', {
          hidden_calendars: [...hidden],
          days: HORIZON_DAYS,
          limit: MAX_ITEMS,
          device: localTimeZone(),
          language: i18n.language,
        });
        const file = widgetFile(upcoming, i18n.language, (key) => i18n.t(key));
        await CalFfi.writeWidgetSnapshot(JSON.stringify(file));
        // iOS only — there is no Siri on the other platform and no native
        // counterpart to call. Kept after the widget write and in its own
        // guard so a failure here cannot cost the widgets their update.
        if (Platform.OS === 'ios') {
          const pickers = await voicePickers(await listCalendars(), hidden);
          await CalFfi.writeVoicePickers(JSON.stringify(pickers)).catch(() => undefined);
        }
      } catch {
        // A bridge hiccup, a missing container, an account that failed to list:
        // the widget keeps its previous snapshot, which is stale but coherent.
      }
    } while (rerun);
  } finally {
    inFlight = false;
  }
}

/**
 * Mount ONCE inside the TaskStore provider (it reads dataVersion), next to
 * `useAppBadge`. Keeps the widgets in step with the app on every trigger that
 * can change what is next.
 */
export function useWidgetSnapshot(): void {
  const { dataVersion, invalidateData } = useTaskStore();
  const dayKey = useCurrentDayKey();

  // Through the startup gate like every other app-global scan: during launch the
  // many mount + cache-flush triggers collapse into ONE deferred pass, so this
  // full-catalog fan-out never competes with the visible screen's first reads.
  // While an external refresh pass runs, the snapshot is written once at its
  // end, or when the app leaves the foreground: the widget is read on the home
  // screen, and every flush of the pass would otherwise rebuild it.
  const refreshNow = useCallback(() => {
    void refreshWidgetSnapshot().then(() => {
      // A tap performed here — or by the background pass, which had no React
      // to tell — is a task the open views are now wrong about.
      if (consumeQueuedActionsApplied()) invalidateData();
    });
  }, [invalidateData]);
  const refreshWhenSettled = useWhenPassSettled(refreshNow);
  const refresh = useCallback(() => {
    whenStartupSettled('widgetSnapshot', refreshWhenSettled);
  }, [refreshWhenSettled]);

  // Local task mutation + the local-midnight flip (yesterday's rows are no
  // longer next).
  useEffect(() => {
    refresh();
  }, [dataVersion, dayKey, refresh]);

  // Foreground-resume: time has moved on while iOS had the JS suspended, and
  // this is the moment before the user goes back to the home screen — the one
  // place the widget is actually looked at.
  useEffect(() => {
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'active') refresh();
    });
    return () => sub.remove();
  }, [refresh]);

  // Local EVENT writes (the task store's dataVersion does not cover the event
  // editor / delete paths) + external-cache warm passes.
  useEffect(() => subscribeCalendarChanged(refresh), [refresh]);
  useCacheReload('tasks', refresh);
  useCacheReload('calendar', refresh);
}
