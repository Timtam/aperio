import { useEffect } from 'react';
import { AppState, Platform } from 'react-native';
import AsyncStorage from '@react-native-async-storage/async-storage';
import * as Notifications from 'expo-notifications';

import i18n from '../../i18n';
import CalFfi from '../../modules/cal-ffi';
import type { PendingLeft } from '../../modules/cal-ffi/src/CalFfi.types';
import { logLine } from '../api/logs';
import { isAppLockEngaged, isAuthenticating, isOsSheetOpen } from './appLock';
import { useAppLockLocked } from './appLockContext';

// What becomes of the changes that wait once Aperio is not in front
// (DESIGN-write-operations.md, F14 and E15). The app sends what it can as it is
// left; what is left then, and what needs you or failed while nobody was
// looking, a notification says. One at a time, which opens the list of the
// pending changes and goes as you come back: Aperio says it itself then
// (`usePendingNews`).

/** The one notification: a newer one takes its place. */
const NOTICE_ID = 'aperio.pending-changes';
/** Its channel on Android, a kind of its own in the system's settings. */
const CHANNEL_ID = 'pending-changes';
/** What a tap on it finds, read by `isPendingNotice`. */
const TAP_DATA = { pendingChanges: true };
/** What the last notification counted: where a change stands, and its id. */
const COUNTED_KEY = 'aperio.pendingNotice.counted';

/** How long an iPhone sends after it was left. iOS grants about half a minute,
 *  and the notification has to fit in it too. */
const LEAVE_MS = 20_000;

let last: Promise<unknown> = Promise.resolve();

/** One after the other: each looks at what the one before counted. */
function inTurn(run: () => Promise<void>): Promise<void> {
  // At once: without it iOS stops the app before its turn may come.
  const held = Platform.OS === 'ios' ? CalFfi.holdBackgroundTime() : null;
  const turn = last
    .then(run)
    .catch((err: unknown) => {
      void logLine(
        'warn',
        `pending changes in the background: ${err instanceof Error ? err.message : String(err)}`,
      );
    })
    .finally(() => held != null && CalFfi.releaseBackgroundTime(held));
  last = turn;
  return turn;
}

async function counted(): Promise<string[]> {
  try {
    return JSON.parse((await AsyncStorage.getItem(COUNTED_KEY)) ?? '[]') as string[];
  } catch {
    // Unknown: said once more, never not at all.
    return [];
  }
}

const count = (now: string[]): Promise<void> =>
  AsyncStorage.setItem(COUNTED_KEY, JSON.stringify(now));

/** Whether the notification is still there: you may have swiped it away. */
const stands = async (): Promise<boolean> =>
  (await Notifications.getPresentedNotificationsAsync()).some(
    (shown) => shown.request.identifier === NOTICE_ID,
  );

/**
 * Say what is `left` for you: what waits for your decision, failed, or waits
 * until you signed in again, and on an iPhone also what still waits, as only you
 * can let that go on (F14). Android sends it without you (E15).
 *
 * With a sound where the last notification did not say it. Without one as you
 * are `leaving`, and where the one that stands says more than is left by now.
 */
async function notice(left: PendingLeft, leaving: boolean): Promise<void> {
  const { questions, failed, signIn } = left;
  const waiting = Platform.OS === 'ios' ? left.waiting : [];
  const counts = { questions, failed, signIn, waiting };
  const now = Object.entries(counts).flatMap(([where, ids]) => ids.map((id) => `${where} ${id}`));
  if (now.length === 0) {
    // What failed again after you tried it anew is news.
    await count(now);
    return clear();
  }
  const known = await counted();
  const loud = now.some((one) => !known.includes(one));
  const outdated = async () => now.length < known.length && (await stands());
  if (!loud && !leaving && !(await outdated())) return;
  // Asked for where reminders are set up, never from here.
  if (!(await Notifications.getPermissionsAsync()).granted) return;
  if (Platform.OS === 'android') {
    await Notifications.setNotificationChannelAsync(CHANNEL_ID, {
      name: i18n.t('pendingChanges.title'),
      importance: Notifications.AndroidImportance.DEFAULT,
    });
  }
  // Back in the meantime: Aperio says it itself.
  if (AppState.currentState === 'active') return;
  const say = (key: string, count: number) => (count === 0 ? [] : [i18n.t(key, { count })]);
  await Notifications.scheduleNotificationAsync({
    identifier: NOTICE_ID,
    content: {
      title: i18n.t('pendingChanges.title'),
      body: [
        ...say('pendingChanges.status.question', questions.length),
        ...say('pendingChanges.status.failed', failed.length),
        ...say('pendingChanges.status.signIn', signIn.length),
        ...say('pendingChanges.left', waiting.length),
      ].join(' '),
      sound: loud ? 'default' : false,
      ...(loud ? {} : { interruptionLevel: 'passive' as const }),
      data: TAP_DATA,
    },
    trigger: { channelId: CHANNEL_ID },
  });
  await count(now);
}

async function clear(): Promise<void> {
  await Notifications.dismissNotificationAsync(NOTICE_ID);
}

/** Whether a tapped notification's `data` is this one's: it opens the list. */
export const isPendingNotice = (data: unknown): boolean =>
  (data as Partial<typeof TAP_DATA> | null | undefined)?.pendingChanges === true;

/** The app was left: send what waits, and say what is left of it. */
function leave(): void {
  const android = Platform.OS === 'android';
  // Behind a sheet of the system's own, such as the one that asks for the
  // device's code: nobody left. On an iPhone such a sheet leaves the app in front.
  if (android && (isAuthenticating() || isOsSheetOpen())) return;
  void inTurn(async () => {
    // Android goes on for a while, and the job takes over from there.
    await notice(
      await (android ? CalFfi.planPendingSend(true) : CalFfi.sendPendingWithin(LEAVE_MS)),
      true,
    );
  });
}

/** The app is in front again, and says it itself. */
function back(): void {
  void inTurn(async () => {
    // Left once more before its turn came, or not unlocked yet: what was said
    // stands.
    if (AppState.currentState !== 'background' && !isAppLockEngaged()) await clear();
  });
}

/** A background round is done with what it sent: say what it could not. */
export const noticePendingAfterRound = (): Promise<void> =>
  inTurn(async () => {
    const android = Platform.OS === 'android';
    await notice(await (android ? CalFfi.planPendingSend(true) : CalFfi.pendingLeft()), false);
  });

/** Mounted once near the app's root. */
export function usePendingInBackground(): void {
  const locked = useAppLockLocked();
  // At the start, and once the lock is gone.
  useEffect(() => {
    if (!locked) back();
  }, [locked]);
  useEffect(() => {
    const states = AppState.addEventListener('change', (state) => {
      if (state === 'active') back();
      if (state === 'background') leave();
    });
    // Android goes on sending after it was left, with or without the job, and on
    // both a save may be on its way for longer than was waited for it. No timer
    // runs meanwhile, so one that is going now is not waited for: what becomes of
    // it comes here as well. A save that has to wait since has no job yet.
    const changes = CalFfi.addListener('onPendingChanges', () => {
      if (AppState.currentState !== 'background') return;
      void inTurn(async () => {
        const android = Platform.OS === 'android';
        const left = await (android ? CalFfi.planPendingSend(false) : CalFfi.pendingLeft());
        if (!left.goesNow) await notice(left, false);
      });
    });
    return () => {
      states.remove();
      changes.remove();
    };
  }, []);
}
