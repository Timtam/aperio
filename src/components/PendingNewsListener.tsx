import { useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';
import { parseDayKey, pendingNewsSentence } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { pendingNews } from '../api/client';
import { useDateFormat } from '../intl/dateFormat';
import { applyStoredLanguage } from '../intl/language';
import { useToast } from '../state/toastContext';

/** How long the list of the pending changes has to stay as it is before what is
 *  new in it is said: the changes of one account arrive one after the other. */
const SETTLE_MS = 1_500;

/**
 * Says once what became of the changes that waited: which arrived, which the
 * provider turned down, which need a decision (`DESIGN-write-operations.md`
 * §9.4.7). While the window is not in front nobody would hear or see it, so it
 * is asked for when you come back. Renders nothing.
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

  useEffect(() => {
    let timer: number | null = null;
    const look = () => {
      if (timer != null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        if (!document.hasFocus()) return;
        say.current().catch((err) => console.warn('pending_news failed', err));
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
    look();
    return () => {
      over = true;
      stop?.();
      window.removeEventListener('focus', look);
      if (timer != null) window.clearTimeout(timer);
    };
  }, []);

  return null;
}
