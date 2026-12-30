import { coreRule, tapOpens, type Tap } from '@aperio/shared';
import * as Linking from 'expo-linking';
import * as Notifications from 'expo-notifications';
import { useEffect, useRef, useState } from 'react';
import { Platform } from 'react-native';

import CalFfi from '../../modules/cal-ffi';
import { logLine } from '../api/logs';
import {
  navigateNested,
  openPendingChanges,
  whenNavigationReady,
} from '../navigation/navigationRef';
import { newTapToken } from '../navigation/routeTokens';
import { useAppLockLocked } from '../state/appLockContext';
import i18n from '../../i18n';
import { announceAround } from '../a11y/speechHold';
import { closeDayStartReview, requestDayStartReview } from '../state/dayStartRequest';
import { readEditor, tellWhyNot } from '../state/eventEditors';

/**
 * Open what a tapped notification is about. `'locked'` when the lock came up
 * while the event was being read: nothing was opened, and the tap waits for
 * the unlock again.
 */
async function openTap(tap: Tap, isLocked: () => boolean): Promise<'opened' | 'locked'> {
  await whenNavigationReady();
  const opens = await tapOpens(tap);
  if (opens.kind === 'day_start') {
    requestDayStartReview();
    return 'opened';
  }
  if (opens.kind === 'gone') {
    announceAround(i18n.t('dialogs.reminders.tapNotFound'));
    return 'opened';
  }
  let open: () => void;
  if (opens.kind === 'pending_changes') {
    open = openPendingChanges;
  } else if (opens.kind === 'task') {
    const { id: taskId, list_id: listId } = opens.task;
    open = () =>
      navigateNested('TasksTab', 'TaskEditor', { taskId, listId, tapToken: newTapToken() });
  } else {
    const row = { ...opens, opens: 'row' as const };
    const t = (key: string, vars?: Record<string, unknown>) => i18n.t(key, vars);
    const editor = await readEditor(row, { t, language: i18n.language });
    if (editor === null) return 'opened';
    open =
      'why' in editor
        ? () => void tellWhyNot(row, editor.why, t)
        : () => navigateNested('CalendarTab', 'EventEditor', editor.params);
  }
  // The reads take a moment, and the app can be covered again by then.
  if (isLocked()) return 'locked';
  // The day-start review is a native modal: an editor opened under it would
  // be out of sight and out of reach.
  closeDayStartReview();
  open();
  return 'opened';
}

/**
 * A tap on a reminder opens its appointment or task; a tap on the day-start
 * notification opens the day-start review (TODO A5, DESIGN §14.3); a tap on the
 * one about the pending changes opens their list; a tap on a Live Activity opens
 * its appointment (DESIGN-live-activities.md).
 *
 * The response is the LAST one the OS handed over, which also covers the tap
 * that started the app. It is cleared once taken, so a remount does not open
 * it again, and acted on only while the app lock is open — the editor and the
 * review present above everything, the lock cover included.
 */
export function ReminderTapRouter() {
  const response = Notifications.useLastNotificationResponse();
  const locked = useAppLockLocked();
  const lockedRef = useRef(locked);
  lockedRef.current = locked;
  const handled = useRef<string | null>(null);
  const [waiting, setWaiting] = useState<Tap | null>(null);

  useEffect(() => {
    if (response == null) return;
    // A tap on the notification itself; an action button would mean something
    // else (TODO A5: snooze, done).
    if (response.actionIdentifier !== Notifications.DEFAULT_ACTION_IDENTIFIER) return;
    const seen = `${response.notification.request.identifier}@${response.notification.date}`;
    if (handled.current === seen) return;
    handled.current = seen;
    Notifications.clearLastNotificationResponse();
    const tap = coreRule('tap_of', response.notification.request.content.data);
    if (tap != null) setWaiting(tap);
  }, [response]);

  // A tapped Live Activity opens Aperio with its address, at launch or while
  // it runs. Other addresses (a shared calendar file) are someone else's.
  useEffect(() => {
    const take = (url: string | null) => {
      const tap = url ? coreRule('tap_of_address', url) : null;
      if (tap == null) return;
      // Taken: Expo's record of the last link must not hand it out again
      // when this mounts anew (on iOS, a window that reconnects).
      Linking.clearInitialURL();
      setWaiting(tap);
    };
    // The link that opened the app.
    // - Android: the activity's launch intent, once per launch
    //   (`takeLaunchLink`). Android hands the same intent to an activity it
    //   recreates (a font size or language change), and Expo records its URL
    //   again each time, so its record would open the appointment again.
    // - iOS: Expo's record rather than React Native's initial URL. Under the
    //   scene life cycle a window that connects to an Aperio already running
    //   (started in the background, `modules/background-launch`) brings its
    //   link to Expo's app-delegate subscriber only; React Native keeps the
    //   initial URL of its first start and sends no event for it.
    if (Platform.OS === 'android') {
      void CalFfi.takeLaunchLink().then(take, () => undefined);
    } else {
      take(Linking.getLinkingURL());
    }
    const subscription = Linking.addEventListener('url', ({ url }) => take(url));
    return () => subscription.remove();
  }, []);

  useEffect(() => {
    if (waiting == null || locked) return;
    const tap = waiting;
    setWaiting(null);
    openTap(tap, () => lockedRef.current)
      .then((outcome) => {
        // Covered again while reading: wait for the next unlock. A newer tap
        // that came in meanwhile wins.
        if (outcome === 'locked') setWaiting((newer) => newer ?? tap);
      })
      .catch((err: unknown) => {
        void logLine(
          'warn',
          `opening a tapped ${tap.kind} notification failed: ${err instanceof Error ? err.message : String(err)}`,
        );
      });
  }, [waiting, locked]);

  return null;
}
