import { useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';
import {
  parseDayKey,
  PENDING_TAP_DATA,
  pendingForYou,
  type PendingLeft,
  pendingNewsSentence,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { pendingLeft, pendingNews } from '../api/client';
import { useDateFormat } from '../intl/dateFormat';
import { applyStoredLanguage } from '../intl/language';
import { notify } from '../state/notify';
import { useToast } from '../state/toastContext';

/** How long the list of the pending changes has to stay as it is before what is
 *  new in it is said: the changes of one account arrive one after the other. */
const SETTLE_MS = 1_500;

/** What needs you, by where it stands and its id. */
const needing = ({ questions, failed, signIn }: PendingLeft): string[] =>
  Object.entries({ questions, failed, signIn }).flatMap(([where, ids]) =>
    ids.map((id) => `${where} ${id}`),
  );

/**
 * Says once what became of the changes that waited: which arrived, which the
 * provider turned down, which need a decision (`DESIGN-write-operations.md`
 * §9.4.7). While the window is not in front nobody would hear or see it, so it
 * is asked for when you come back. What needs you by then, a notification of the
 * system says at once; a click on it opens the list. Renders nothing.
 */
export function PendingNewsListener() {
  const { t, i18n } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { showToast } = useToast();
  // The listeners stay for the life of the window; what they say with is read
  // as it is by then.
  const say = useRef<() => Promise<void>>(async () => {});
  say.current = async () => {
    await applyStoredLanguage().catch(() => undefined);
    const day = (key: string) => {
      const at = parseDayKey(key);
      return at ? fmt.format(at, 'PPP') : key;
    };
    const said = pendingNewsSentence(await pendingNews(), { t, language: i18n.language, day });
    if (said == null) return;
    announce(said.text, said.urgent ? 'assertive' : 'polite');
    showToast({ message: said.text, announced: true });
  };

  /** What needed you when that was last said, here or in a notification. */
  const known = useRef<readonly string[]>([]);
  const tell = useRef<() => Promise<void>>(async () => {});
  tell.current = async () => {
    const left = await pendingLeft();
    // What is on its way may need you next, and says so then.
    if (left.goesNow) return;
    const now = needing(left);
    const isNew = now.some((one) => !known.current.includes(one));
    if (isNew && document.hasFocus()) return;
    known.current = now;
    if (!isNew) return;
    await applyStoredLanguage().catch(() => undefined);
    await notify(
      t('pendingChanges.title'),
      pendingForYou(left, t),
      'pending changes notification',
      PENDING_TAP_DATA,
    );
  };

  useEffect(() => {
    let timer: number | null = null;
    const look = () => {
      if (timer != null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        if (!document.hasFocus()) {
          tell.current().catch((err) => console.warn('pending_left failed', err));
          return;
        }
        say
          .current()
          .then(pendingLeft)
          .then((left) => {
            // An account to sign in to again is no news of its changes: that was not said.
            const said = needing({ ...left, signIn: [] });
            const before = needing(left).filter((one) => known.current.includes(one));
            known.current = [...said, ...before];
          })
          .catch((err) => console.warn('pending_news failed', err));
      }, SETTLE_MS);
    };
    let over = false;
    let stop: (() => void) | null = null;
    listen('pending-changes', look)
      .then((end) => {
        if (over) end();
        else stop = end;
      })
      .catch((err) => console.warn('pending-changes listen failed', err));
    window.addEventListener('focus', look);
    window.addEventListener('blur', look);
    look();
    return () => {
      over = true;
      stop?.();
      window.removeEventListener('focus', look);
      window.removeEventListener('blur', look);
      if (timer != null) window.clearTimeout(timer);
    };
  }, []);

  return null;
}
