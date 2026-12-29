import { useCallback, useEffect, useState } from 'react';
import { Platform } from 'react-native';
import AsyncStorage from '@react-native-async-storage/async-storage';
import * as BackgroundTask from 'expo-background-task';
import * as TaskManager from 'expo-task-manager';

import { freshSettings, hostCall, readSettings } from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';

import { speakChosenLanguage } from '../settings/language';
import { refreshExternalCacheInBackground, syncNow } from '../api/sync';
import { logLine } from '../api/logs';
import { endFromLastPlan } from '../liveActivities';
import {
  duringBackgroundRound,
  markExternalCachesSettled,
  rescheduleReminders,
} from '../reminders/scheduler';
import { settleExternalCaches } from './cacheSettle';
import { noticePendingAfterRound } from './pendingNotice';
import { drainQueuedActions } from './queuedActions';
import { refreshWidgetSnapshot } from './widgetSnapshot';

// OS-scheduled background sync — while nobody has the app in front, the host starts
// no round of its own (`useInFront.ts`):
// wake the app while it's backgrounded/closed to run a sync round, so a peer's
// changes and any new reminders land without the user reopening the app. iOS
// uses BGTaskScheduler, Android WorkManager (both via expo-background-task). The
// timing is the OS's call — Android enforces a >= 15-minute floor, iOS picks its
// own windows (often overnight, battery/network permitting) — so this is a
// best-effort catch-up, NOT a precise scheduler.
//
// DEVICE-LOCAL on/off (default on), stored in AsyncStorage like the haptics /
// app-badge prefs — a per-device behaviour, not synced. The setter (un)registers
// the OS task immediately; `initBackgroundSync` reconciles registration to the
// stored pref on launch.

export const BACKGROUND_SYNC_TASK = 'aperio.background-sync';

const KEY = 'aperio.backgroundSync.enabled';
// The cadence last handed to the OS, so a changed refresh interval — here or
// from another device — registers the task again. A plain register of a task
// that exists keeps the cadence it was first given (WorkManager keeps an
// enqueued worker; iOS keeps its request).
const MINUTES_KEY = 'aperio.backgroundSync.minutes';
const DEFAULT_ENABLED = true;
const MIN_BACKGROUND_INTERVAL_MINUTES = 15;

let cached = DEFAULT_ENABLED;
let known: Promise<void> | null = null;
/** Once `cached` is what is stored: the default registered a task that is switched off. */
function choiceKnown(): Promise<void> {
  known ??= AsyncStorage.getItem(KEY).then(
    (stored) => {
      if (stored != null) cached = stored === 'true';
    },
    () => undefined,
  );
  return known;
}

// Define the task at module scope: Expo requires the handler to be registered as
// the JS bundle loads, including in the headless background context. The handler
// runs ONE guarded sync round + reschedules local reminders for any freshly
// pulled items. Silent + best-effort, exactly like the foreground auto-rounds —
// a missing target or a transient error must never surface.
TaskManager.defineTask(BACKGROUND_SYNC_TASK, () => duringBackgroundRound(backgroundRound));

async function backgroundRound(): Promise<BackgroundTask.BackgroundTaskResult> {
  try {
    // Said at once: a round iOS cuts short leaves no line of its own, and
    // "not woken" and "woken but cut short" have to be told apart afterwards
    // (Toni's iPhone, 2026-11-17).
    void logLine('info', 'background round: started');
    // In the language the user chose, before anything below words a
    // notification, the widget or a Live Activity. Only the app's screens
    // applied the stored choice (`useChosenLanguage`), and a round in a
    // background launch runs without them: iOS starts React Native without a
    // window there (modules/background-launch), Android's headless runs never
    // had one. i18n would otherwise be the device's language.
    await freshSettings().then(speakChosenLanguage).catch(() => undefined);
    // What is over is ended FIRST, from the last plan and without the
    // network: the providers below can take the whole of iOS's thirty
    // seconds, and an activity left on the lock screen until the app is next
    // opened is the one thing a late round must not cost (iPhone only).
    await endFromLastPlan();
    // Then ask the calendar and task PROVIDERS for anything new, before the
    // rest, because it is the slowest part and everything below reads what it
    // lands.
    //
    // This used to be missing entirely, and its absence is easy to miss: the
    // round ran `syncNow`, which is the DEVICE-TO-DEVICE engine — it carries a
    // peer's edits over WebDAV and knows nothing about iCloud or Google. So a
    // background round refreshed nothing from the accounts and then wrote a
    // widget snapshot out of an untouched cache. Correct-looking, and always one
    // warm pass behind.
    //
    // What the round did is gathered as it goes and written as ONE line at the
    // end. This is the only path nobody can watch happen, and it used to leave
    // no trace of its two most interesting steps — the sync log records the peer
    // round and nothing else, so "the pull worked but the widget was wrong" had
    // evidence on neither side of it.
    const started = Date.now();
    // The changes that wait for their provider go beside all that, not before
    // it: iOS gives thirty seconds for both.
    const sent = hostCall('send_pending_within', { within_ms: SEND_BUDGET_MS }).catch(
      (err: unknown) => {
        void logLine(
          'warn',
          `background round: pending changes: ${err instanceof Error ? err.message : String(err)}`,
        );
      },
    );
    let applied = 0;
    let syncFailed = false;
    // Automatic, so un-forced: nobody asked, and a busy provider or a blip
    // must fail a second round before it warns (decision 271).
    await refreshExternalCacheInBackground().catch(() => undefined);
    // A failed device sync (the server unreachable, a round already under
    // way) is the sync's own business: it used to throw the whole round away,
    // and with it the reminders, the Live Activities and the widget below.
    if (await hostCall('get_sync_status').then((s) => s.configured, () => false)) {
      try {
        applied = (await syncNow('background')).applied;
      } catch (err) {
        syncFailed = true;
        void logLine(
          'warn',
          `background round: device sync failed: ${err instanceof Error ? err.message : String(err)}`,
        );
      }
    }
    // Whether the pass FINISHED within the budget. Running out is not a failure,
    // but it is the difference between "the providers had nothing new" and "we
    // stopped asking" — and without it in the log those two look identical.
    const settled = await settleExternalCaches(async () => {}, {
      capMs: EXTERNAL_REFRESH_BUDGET_MS,
      pollMs: EXTERNAL_REFRESH_POLL_MS,
    });
    await sent;
    // A pull may have added/changed events → reschedule the local reminders so
    // their notifications still fire on time. Best-effort: a reminder hiccup
    // must not fail the (successful) sync round. The wait above IS this
    // headless session's cache settle — say so, or the reschedule would kick
    // a second warm pass and poll it against the task's remaining budget.
    markExternalCachesSettled();
    await rescheduleReminders().catch(() => undefined);
    // What was checked off on the widget, or asked of Siri, goes out before the
    // notice: what becomes of it is part of that. After the reminders, and not for
    // longer than the round can bear: a server that does not answer holds each of
    // them up for ten seconds.
    const drain = drainQueuedActions();
    const drained = await within(DRAIN_BUDGET_MS, drain);
    // A task that is done by now does not ring.
    if (drained !== false) await rescheduleReminders().catch(() => undefined);
    await noticePendingAfterRound();
    // Same reasoning for the home-screen widgets, and this is the ONLY path that
    // reaches them without the user opening the app — the in-app triggers all
    // need a foreground. Without it a phone left alone overnight would show
    // yesterday's agenda until it was next unlocked and the app opened.
    let snapshotWritten = true;
    await refreshWidgetSnapshot().catch(() => {
      snapshotWritten = false;
    });
    if (drained === undefined) void sayWhatCameLate(drain);
    await logLine(
      'info',
      `background round: applied=${applied}${syncFailed ? ' (sync failed)' : ''}, providers=${
        settled === 'confirmed' ? 'complete' : 'budget'
      }, widget=${snapshotWritten ? 'written' : 'failed'}, ${
        Date.now() - started
      }ms`,
    );
    return BackgroundTask.BackgroundTaskResult.Success;
  } catch (err) {
    await logLine(
      'warn',
      `background round failed: ${err instanceof Error ? err.message : String(err)}`,
    );
    return BackgroundTask.BackgroundTaskResult.Failed;
  }
}

/** Longest we will sit waiting for the provider pass before writing the
 *  snapshot anyway — a budget, not a completion check.
 *
 *  Running out of it is not a failure. Whatever has landed is written, and the
 *  containers still in flight are picked up by the following round, because the
 *  warm pass persists each one as it completes rather than all at the end.
 *
 *  iOS is the tight side, and it sets the shape: the SHORT task class gives
 *  about thirty seconds in total, nothing tells us which class launched us, and
 *  an expired task counts as a failure that costs future scheduling. So the
 *  number has to hold for the worst case even when we happen to be in the
 *  generous one.
 *
 *  Android has no such trap. WorkManager is the right class from the start and
 *  allows roughly ten minutes, so a pass over several accounts can simply
 *  finish. Sharing iOS's number there was caution borrowed from the wrong
 *  platform: it cut rounds short that had minutes to spare. */
const EXTERNAL_REFRESH_BUDGET_MS = Platform.OS === 'android' ? 120_000 : 15_000;
/** Longest the changes that wait may take of the round. Most rounds find none,
 *  and then it costs nothing. */
const SEND_BUDGET_MS = Platform.OS === 'android' ? 60_000 : 12_000;
/** Longest the requests of the widget and of Siri may take of it. What is not done
 *  by then goes on for as long as the round does, and is asked for again otherwise,
 *  under the same id, so that nothing is created twice. */
const DRAIN_BUDGET_MS = Platform.OS === 'android' ? 60_000 : 5_000;
/** Coarser where the wait is long: the status read crosses the bridge, and two
 *  minutes at twice a second is a few hundred calls to learn one boolean. */
const EXTERNAL_REFRESH_POLL_MS = Platform.OS === 'android' ? 1_000 : 500;
/** What `work` comes to; `undefined` where it takes longer than `budget`. It goes on
 *  then. */
async function within<T>(budget: number, work: Promise<T>): Promise<T | undefined> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<undefined>((resolve) => {
    timer = setTimeout(() => resolve(undefined), budget);
  });
  try {
    return await Promise.race([work, late]);
  } finally {
    clearTimeout(timer);
  }
}

/** The requests of the widget took longer than the round waits for them. The widget
 *  shows those as open by now: it only leaves out what is still to be sent. So it is
 *  written once more after them, and what became of them is said. */
async function sayWhatCameLate(drain: Promise<unknown>): Promise<void> {
  // iOS stops the app as soon as the round is over.
  const held = Platform.OS === 'ios' ? CalFfi.holdBackgroundTime() : null;
  try {
    await drain;
    await refreshWidgetSnapshot();
    await noticePendingAfterRound();
  } catch (err) {
    void logLine(
      'warn',
      `background round: late requests: ${err instanceof Error ? err.message : String(err)}`,
    );
  } finally {
    if (held != null) CalFfi.releaseBackgroundTime(held);
  }
}

/** The refresh interval, at least what WorkManager takes (iOS ignores finer values
 *  anyway); that floor too where it cannot be read. */
async function backgroundIntervalMinutes(): Promise<number> {
  const minutes = await readSettings().then(
    (settings) => settings.refreshMinutes,
    () => MIN_BACKGROUND_INTERVAL_MINUTES,
  );
  return Math.max(MIN_BACKGROUND_INTERVAL_MINUTES, minutes);
}

/** Register the OS background-sync task (idempotent). No-op when the OS reports
 *  the capability unavailable (e.g. iOS Background App Refresh turned off). */
export async function registerBackgroundSync(): Promise<void> {
  try {
    const status = await BackgroundTask.getStatusAsync();
    if (status !== BackgroundTask.BackgroundTaskStatus.Available) return;
    const minutes = await backgroundIntervalMinutes();
    await BackgroundTask.registerTaskAsync(BACKGROUND_SYNC_TASK, {
      minimumInterval: minutes,
    });
    await AsyncStorage.setItem(MINUTES_KEY, String(minutes)).catch(() => undefined);
    // iOS only, and the reason it exists is worth stating where it is called:
    // expo-background-task asks for a PROCESSING task, the class iOS runs when
    // the device is idle and preferably charging — overnight, in practice. This
    // arms a second wake-up of the SHORT class, which the system spreads across
    // the day. Both run the same handler above.
    if (Platform.OS === 'ios') {
      await CalFfi.enableBackgroundRefresh(minutes).catch(() => undefined);
    }
  } catch {
    // Best-effort; registration can fail on an unsupported platform.
  }
}

/** Unregister the OS background-sync task (idempotent). */
export async function unregisterBackgroundSync(): Promise<void> {
  try {
    if (await TaskManager.isTaskRegisteredAsync(BACKGROUND_SYNC_TASK)) {
      await BackgroundTask.unregisterTaskAsync(BACKGROUND_SYNC_TASK);
    }
  } catch {
    // Best-effort.
  }
  // Outside the guard above: the short wake-up is armed separately, so it has to
  // be cancelled even when unregistering the OS task threw or found nothing.
  if (Platform.OS === 'ios') {
    await CalFfi.disableBackgroundRefresh().catch(() => undefined);
  }
  await AsyncStorage.removeItem(MINUTES_KEY).catch(() => undefined);
}

/** Keep the OS task at the cadence the refresh interval asks for (at least 15
 *  minutes): registered again when that changed since it was last handed over,
 *  else registered as it is (idempotent, and it puts back a task the OS lost).
 *  Nothing when background sync is off. */
export async function followBackgroundInterval(): Promise<void> {
  await choiceKnown();
  if (!cached) return;
  let had: string | null = null;
  try {
    had = await AsyncStorage.getItem(MINUTES_KEY);
  } catch {
    // Unknown: register again, which is never wrong.
  }
  const want = await backgroundIntervalMinutes();
  if (had !== String(want)) await unregisterBackgroundSync();
  await registerBackgroundSync();
}

/** Load the stored pref and reconcile the OS registration to match. Call once on
 *  app start (`useInFront`). */
export async function initBackgroundSync(): Promise<void> {
  await choiceKnown();
  if (cached) await followBackgroundInterval();
  else await unregisterBackgroundSync();
}

async function persist(enabled: boolean): Promise<void> {
  cached = enabled;
  try {
    await AsyncStorage.setItem(KEY, String(enabled));
  } catch {
    // Best-effort.
  }
  if (enabled) await registerBackgroundSync();
  else await unregisterBackgroundSync();
}

/** Settings hook: the current value + a setter that persists and (un)registers
 *  the OS task immediately. Mirrors `useHapticsPref` / `useAppBadgePref`. */
export function useBackgroundSyncPref(): [boolean, (next: boolean) => void] {
  const [enabled, setEnabled] = useState(cached);
  useEffect(() => {
    void AsyncStorage.getItem(KEY).then((v) => {
      if (v != null) setEnabled(v === 'true');
    });
  }, []);
  const set = useCallback((next: boolean) => {
    setEnabled(next);
    void persist(next);
  }, []);
  return [enabled, set];
}
