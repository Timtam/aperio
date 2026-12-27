import { useEffect, useRef } from 'react';
import { AppState } from 'react-native';
import { parseDayKey, pendingNewsSentence } from '@aperio/shared';

import i18n from '../../i18n';
import CalFfi from '../../modules/cal-ffi';
import { sayWhole } from '../a11y/speechHold';
import { pendingNews } from '../api/pendingChanges';
import { formatLongDate } from '../intl/dateFormat';
import { applyLanguageChoice, readLanguageChoice } from '../settings/language';
import { useAppLockLocked } from './appLockContext';
import { keepRefusedRequests, showRequestNotices } from './requestNotice';

/** How long the list of the pending changes has to stay as it is before what is
 *  new in it is said: the changes of one account arrive one after the other. */
const SETTLE_MS = 1_500;

/**
 * Says once what became of the changes that waited: which arrived, which the
 * provider turned down, which need a decision (`DESIGN-write-operations.md`
 * §9.4.7), as on the desktop (`PendingNewsListener`). While the app is in the
 * background or locked nobody hears it, and the lock would let titles through,
 * so it is asked for once you are back. It comes only once, often while a refresh
 * runs, so the refresh's own sentences wait until it was said whole (`sayWhole`).
 * What needs you or failed also shows on the settings tab and in the list there. What was
 * asked of Siri and turned away an alert says instead (`requestNotice.ts`).
 */
export function usePendingNews(): void {
  const locked = useAppLockLocked();
  const lockedNow = useRef(locked);
  lockedNow.current = locked;
  const look = useRef<() => void>(() => {});

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const heard = () => AppState.currentState === 'active' && !lockedNow.current;
    const say = async () => {
      await readLanguageChoice().then(applyLanguageChoice, () => undefined);
      if (!heard()) return;
      const day = (key: string) => {
        const at = parseDayKey(key);
        return at ? formatLongDate(at, i18n.language) : key;
      };
      const said = pendingNewsSentence(await keepRefusedRequests(await pendingNews()), {
        t: i18n.t,
        language: i18n.language,
        day,
      });
      if (said != null) await sayWhole(said.text);
      void showRequestNotices();
    };
    look.current = () => {
      if (timer != null) clearTimeout(timer);
      timer = setTimeout(() => {
        timer = null;
        if (!heard()) return;
        say().catch((err) => console.warn('pendingNews failed', err));
      }, SETTLE_MS);
    };
    const changes = CalFfi.addListener('onPendingChanges', () => look.current());
    const states = AppState.addEventListener('change', () => look.current());
    return () => {
      changes.remove();
      states.remove();
      if (timer != null) clearTimeout(timer);
    };
  }, []);

  // At the start, and once the lock is gone.
  useEffect(() => look.current(), [locked]);
}
