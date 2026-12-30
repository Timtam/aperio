import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AppState } from 'react-native';

import { beginDay, errorWireText, isDayDue, say, todayIsoKey } from '@aperio/shared';

import { announceAround, whenNothingHeld } from '../a11y/speechHold';
import { logLine } from '../api/logs';
import { useAppLockLocked } from './appLockContext';
import { onDayStartReviewRequests } from './dayStartRequest';
import { whenDeviceAccessSettled } from './deviceAccessGate';
import { notify } from './notify';
import { whenStartupSettled } from './startupGate';
import { useTaskStore } from './taskStoreContext';

/** The review as the app shows it. */
export interface ReviewOnScreen {
  /** Each opening is another review. */
  id: number;
  isOpen: boolean;
  /** What the start of the day did, for the review to say with its own first words. */
  lead: string;
}

/** What is still to be said and opened, and the day it is about. */
interface Held {
  said: string;
  opens: boolean;
  day: string;
}

const NOTHING: Held = { said: '', opens: false, day: '' };

/**
 * Begins the day on this phone, as the desktop's `DayStartReviewChecker` does: the core does
 * it and says it, and the review opens where there is something for you. Asked at launch, on
 * each return to the app and once it is unlocked: iOS stops a clock in the background, and the
 * system rings meanwhile (`scheduler.ts`).
 *
 * Under the lock's cover nothing is said or opened, as the review would stand above it: what
 * is left is held until the unlock, on the same day. Left while the accounts are read, the day
 * does not begin before the app is back.
 *
 * Mount once. The review overlays any tab, so it is no screen of the navigation.
 */
export function useDayStartChecks(): { review: ReviewOnScreen; closeReview: () => void } {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const { invalidateData } = useTaskStore();
  const [review, setReview] = useState<ReviewOnScreen>({ id: 0, isOpen: false, lead: '' });
  const isLocked = useAppLockLocked();
  const lockedNow = useRef(isLocked);
  lockedNow.current = isLocked;

  const isOpen = useRef(false);
  const open = useCallback(
    (lead: string) => {
      if (isOpen.current) {
        // Left open overnight, say: it said its first words long ago.
        invalidateData();
        if (lead !== '') announceAround(lead);
        return;
      }
      isOpen.current = true;
      setReview(({ id }) => ({ id: id + 1, isOpen: true, lead }));
    },
    [invalidateData],
  );

  // A tap on the notification asked for the review: it opens once the day has begun, which
  // may move its rows, and also where there is nothing new.
  const isAsked = useRef(false);
  const closeReview = useCallback(() => {
    isOpen.current = false;
    isAsked.current = false;
    setReview((shown) => ({ ...shown, isOpen: false }));
  }, []);

  const held = useRef(NOTHING);
  const runs = useRef(false);
  // Back in front before the last run was through, which may have found nobody there.
  const runsAgain = useRef(false);
  const run = useCallback(async () => {
    if (lockedNow.current) return;
    runsAgain.current = runs.current;
    if (runs.current) return;
    runs.current = true;
    const { said: before, opens: opened, day } = held.current;
    held.current = NOTHING;
    const isToday = day === todayIsoKey();
    const said = isToday && before !== '' ? [before] : [];
    let opens = isToday && opened;
    try {
      if (await isDayDue()) {
        // The system may be asking for the calendars of the device: the review must not open
        // under that, and what it allows is read first (decision 166).
        await whenDeviceAccessSettled();
        // It may take a while, and then the review takes the focus along.
        if (!lockedNow.current) announceAround(t('dialogs.dayStartReview.checking'));
        const begun = await beginDay(true);
        const did = say(begun.said, t, language);
        if (did !== '') {
          said.push(did);
          invalidateData();
        }
        opens ||= begun.opens;
        if (begun.notice) {
          const { title, body } = begun.notice;
          void notify(say(title, t, language), say(body, t, language), 'day start', {
            kind: 'day_start',
          });
        }
      }
    } catch (err) {
      void logLine('warn', `the day could not begin: ${errorWireText(err)}`);
    }
    // The review takes the focus, which would cut off a sentence that is said only once.
    if (opens || isAsked.current) await whenNothingHeld();
    runs.current = false;
    const all = said.join(' ');
    if (lockedNow.current) {
      held.current = { said: all, opens, day: todayIsoKey() };
      return;
    }
    if (opens || isAsked.current) {
      isAsked.current = false;
      open(all);
    } else if (all !== '') {
      announceAround(all);
    }
    if (runsAgain.current) void run();
  }, [t, language, invalidateData, open]);

  useEffect(
    () =>
      onDayStartReviewRequests({
        open: () => {
          isAsked.current = true;
          void run();
        },
        close: closeReview,
      }),
    [closeReview, run],
  );

  // After the visible screen has read what it shows.
  useEffect(() => {
    if (isLocked) return;
    const looks = () => whenStartupSettled('dayStart', () => void run());
    looks();
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'active') looks();
    });
    return () => sub.remove();
  }, [isLocked, run]);

  return { review, closeReview };
}
