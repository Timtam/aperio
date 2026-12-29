import { useCallback, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import {
  beginDay,
  type CarryBack,
  dayStartActions,
  isDayDue,
  say,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useDialogState } from '../state/dialogStateContext';
import { notify } from '../state/notify';
import { pageBusy } from '../state/pageBusy';
import { useToast } from '../state/toastContext';
import { useTaskActions } from '../state/useTaskActions';

/** How often the core is asked whether the day has come: a time of day, the end of "later",
 *  and midnight itself may pass while the app stands open. */
const LOOKS_EVERY_MS = 60_000;

/**
 * Begins the day on this device, as the phone's `useDayStartChecks` does: the core does it
 * and says it, and the review opens where there is something for you. Not beside an open
 * dialog, whose words it would cut off. The accounts are read first, so you may be busy with
 * something by then: the review waits for a dialog to close and for a field to be left.
 */
export function DayStartReviewChecker() {
  const { mode, openDayStartReview, invalidateData } = useDialogState();
  const announce = useAnnouncer();
  const { showToast } = useToast();
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const actions = useTaskActions();
  const { kind } = mode;

  const reviewWaits = useRef(false);
  // A click on the notification opened the review meanwhile: that one was the day's.
  const reviewShown = useRef(false);
  const isFree = useRef(true);
  const openIfFree = useCallback(
    (lead?: string) => {
      const opens = isFree.current && !pageBusy();
      reviewWaits.current = !opens;
      if (opens) openDayStartReview(lead);
      return opens;
    },
    [openDayStartReview],
  );
  useEffect(() => {
    isFree.current = kind === 'none';
    if (kind === 'dayStartReview') {
      reviewShown.current = true;
      reviewWaits.current = false;
    }
    const goOn = () => {
      if (reviewWaits.current) openIfFree();
    };
    goOn();
    document.addEventListener('focusin', goOn);
    return () => document.removeEventListener('focusin', goOn);
  }, [kind, openIfFree]);

  const takeBack = useCallback(
    async (back: CarryBack) => {
      const { said } = await dayStartActions(t, language, actions).takeBack(back);
      invalidateData();
      announce(said);
    },
    [t, language, actions, invalidateData, announce],
  );

  const begins = useRef(false);
  const begin = useCallback(async () => {
    if (begins.current) return;
    begins.current = true;
    try {
      if (!(await isDayDue())) return;
      reviewShown.current = false;
      const { said: did, opens, notice, offers } = await beginDay(false);
      const said = say(did, t, language);
      if (notice) {
        const { title, body } = notice;
        void notify(say(title, t, language), say(body, t, language), 'day start', {
          kind: 'day_start',
        });
      }
      for (const { said: offered, back } of offers) {
        showToast({
          message: say(offered, t, language),
          undo: back ? { action: () => takeBack(back) } : undefined,
        });
      }
      if (said !== '') invalidateData();
      // The review says it with its own first words, which would cut it off.
      const isSaid = opens && !reviewShown.current && openIfFree(said === '' ? undefined : said);
      if (!isSaid && said !== '') announce(said);
    } catch (err) {
      console.warn('the day could not begin', err);
    } finally {
      begins.current = false;
    }
  }, [t, language, announce, showToast, takeBack, invalidateData, openIfFree]);

  useEffect(() => {
    if (kind !== 'none') return;
    void begin();
    const looks = window.setInterval(() => void begin(), LOOKS_EVERY_MS);
    return () => window.clearInterval(looks);
  }, [kind, begin]);

  return null;
}
