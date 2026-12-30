import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { onHostEvent, refreshEnd, say, withPending, type Message } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { speakChosenLanguage } from '../intl/useChosenLanguage';
import { useCacheRefresh } from '../state/useCacheRefresh';
import { usePendingList } from '../state/usePendingList';

/**
 * Compact toolbar control for the external-adapter snapshot cache
 * (CACHE-3). Shows a spinning glyph while a background warm pass runs
 * and doubles as a manual "refresh now" button when idle. The tooltip
 * surfaces when external data was last refreshed, so the user knows the
 * snapshot they see may be slightly behind the provider. It also names what
 * has not reached its provider yet, and when that goes next (E4); the list
 * itself is in the settings. F5 does the same from anywhere. It also says when an
 * account cannot be read any more.
 *
 * Distinct from `SyncStatusIndicator` (cross-device event-log sync) —
 * this is about how fresh the *external provider* mirror is.
 */
export function CacheRefreshIndicator() {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { refreshing, lastRefreshedAt, fetchedTargets, totalTargets, refreshNow } =
    useCacheRefresh();

  // A warning about the accounts, and where to read more.
  const inWords = useRef((_: Message): string => '');
  inWords.current = (warning) =>
    warning.length === 0
      ? ''
      : `${say(warning, t, i18n.language)} ${t('dialogs.accounts.refreshErrors.details')}`;
  useEffect(
    () =>
      onHostEvent('refresh_failures', (warning) => {
        if (warning.length === 0) return;
        void speakChosenLanguage().then(() => announce(inWords.current(warning)));
      }),
    [announce],
  );

  // Whether the running pass is one the USER started. Background warm passes
  // run on their own all the time; announcing those would be chatter about
  // something nobody asked for.
  const mineRef = useRef(false);
  useEffect(() => {
    if (refreshing || !mineRef.current) return;
    mineRef.current = false;
    // Focus stayed on the button (see below), but a changed accessible name
    // under a focused element is not re-read — so without this the pass ends
    // in silence and the user has no way to know it is done. The sentence
    // names the accounts left not current (decision 180), and a warning still
    // owed rides in the same announcement, so neither replaces the other.
    refreshEnd().then(
      ({ ended, warning }) =>
        announce(`${say(ended, t, i18n.language)} ${inWords.current(warning)}`.trimEnd()),
      () => announce(t('cacheRefresh.ended')),
    );
  }, [refreshing, announce, t, i18n]);

  const lastLabel = lastRefreshedAt
    ? t('cacheRefresh.lastUpdated', {
        time: new Date(lastRefreshedAt).toLocaleString(i18n.language, {
          dateStyle: 'long',
          timeStyle: 'short',
        }),
      })
    : t('cacheRefresh.never');

  // While a pass runs, prefer the live "fetched X of N" once the total is known
  // (the aria-label + tooltip then carry the progress; no aria-live chatter — a
  // screen-reader user reads the current count when they land on the button).
  const refreshingLabel =
    fetchedTargets != null && totalTargets != null
      ? t('cacheRefresh.progress', {
          fetched: fetchedTargets,
          total: totalTargets,
        })
      : t('cacheRefresh.refreshing');

  const pending = usePendingList();
  const needsYou = pending?.needs_you ?? 0;
  const name = withPending(
    refreshing ? refreshingLabel : lastLabel,
    say(pending?.status ?? [], t, i18n.language),
  );

  const start = async () => {
    // The command only QUEUES the pass, so it resolves long before the pass
    // ends — arming after it means the completion announcement is armed only
    // once we know there is a pass to complete, with no race against the
    // effect above.
    if (await refreshNow()) mineRef.current = true;
    // Rejected outright. The spinner going out looks exactly like success from
    // here, so announcing "refreshed" would be a lie told in the one place the
    // user is listening.
    else announce(t('cacheRefresh.failed'));
  };

  // The focus is anywhere then, so it is said that it begins, too. Where a pass
  // runs already, how far it is, and its end is said as well.
  const onF5 = useRef(() => {});
  onF5.current = () => {
    announce(refreshing ? refreshingLabel : t('cacheRefresh.refreshing'));
    if (refreshing) mineRef.current = true;
    else void start();
  };
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'F5' || e.ctrlKey || e.shiftKey || e.altKey || e.metaKey) return;
      e.preventDefault();
      if (!e.repeat) onF5.current();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  return (
    <button
      type="button"
      className={`cache-refresh${refreshing ? ' cache-refresh--spinning' : ''}`}
      onClick={() => {
        // Guarded rather than `disabled`: a native disabled button is removed
        // from the focus order THE INSTANT it flips, and the browser drops
        // focus to <body> rather than moving it anywhere. Pressing this used
        // to strand the screen reader in nothing for the whole pass — and the
        // press is what sets `refreshing`, so it stranded itself.
        if (!refreshing) void start();
      }}
      aria-disabled={refreshing || undefined}
      aria-keyshortcuts="F5"
      // The name, too: a label beside it would have it read twice.
      title={name}
    >
      <span aria-hidden="true" className="cache-refresh__glyph">
        ⟳
      </span>
      {needsYou > 0 && (
        <span aria-hidden="true" className="cache-refresh__count">
          {needsYou}
        </span>
      )}
    </button>
  );
}
