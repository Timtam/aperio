import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';

import {
  onHostEvent,
  say,
  syncStanding,
  watchSyncStanding,
  type SyncRoundReport,
  type SyncStanding,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { syncNow } from '../api/client';
import { useSyncErrorMessage } from '../components/sync/syncErrorMessage';
import { nudgeDataReload } from './dataReloadBus';
import { useDialogState } from './dialogStateContext';
import { notify } from './notify';

/** How the sync stands; `null` until that is read. */
export const useSyncStanding = (): SyncStanding | null =>
  useSyncExternalStore(watchSyncStanding, syncStanding);

/**
 * What follows from a round, whoever started it: it is said, the views read again, and
 * a system notification tells of a conflict whoever does not look at Aperio. For the one
 * place that is always there, the badge.
 */
export function useSyncNews(): void {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  useEffect(
    () =>
      onHostEvent('sync_status', ({ said, urgent, report }) => {
        const words = say(said, t, i18n.language);
        if (words) announce(words, urgent ? 'assertive' : 'polite');
        if (report == null) return;
        // Through the coalescer, so a round amid a pass over the accounts does not
        // reload the views once more than that does.
        if (report.applied > 0) nudgeDataReload();
        const { conflicts } = report;
        if (conflicts > 0) {
          void notify(
            t('syncStatus.notifyConflictTitle'),
            t('syncStatus.notifyConflictBody', { count: conflicts }),
            `notify ${conflicts} sync conflicts`,
          );
        }
      }),
    [t, i18n, announce],
  );

  const { openSyncSchemaTooOld, openSyncStaleResume } = useDialogState();
  const standing = useSyncStanding();
  const required = standing?.schema_too_old ? standing.min_app_version_required : null;
  useOpensOnce(
    required,
    useCallback((version) => openSyncSchemaTooOld(version, ''), [openSyncSchemaTooOld]),
  );
  useOpensOnce(standing?.stale_device_since ?? null, openSyncStaleResume);
}

/** Open a dialog about `what` once, as soon as no other is open: it would take the place
 *  of an editor, and what was typed there. When `what` is over and comes back, it opens
 *  again. */
function useOpensOnce(what: string | null, open: (what: string) => void): void {
  const { mode } = useDialogState();
  const opened = useRef(false);
  const isFree = mode.kind === 'none';
  useEffect(() => {
    if (what === null) {
      opened.current = false;
    } else if (isFree && !opened.current) {
      opened.current = true;
      open(what);
    }
  }, [what, isFree, open]);
}

/** A round from a button. */
export function useSyncRound(): {
  /** What the last round did that ended while this is shown, whoever asked for it. */
  lastReport: SyncRoundReport | null;
  /** Why the one asked for failed, or was not begun; until the next one ends. */
  failure: string | null;
  /** Whether the button waits for its round. */
  triggering: boolean;
  triggerSync: () => Promise<void>;
} {
  const messageForError = useSyncErrorMessage();
  const [lastReport, setLastReport] = useState<SyncRoundReport | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [triggering, setTriggering] = useState(false);

  useEffect(
    () =>
      onHostEvent('sync_status', ({ in_flight, report }) => {
        if (in_flight) return;
        if (report != null) setLastReport(report);
        // Its own round ends before it answers: what that says is set after this.
        setFailure(null);
      }),
    [],
  );

  const triggerSync = useCallback(async () => {
    setTriggering(true);
    setFailure(null);
    try {
      await syncNow();
    } catch (err) {
      console.warn('sync_now failed', err);
      setFailure(messageForError(err));
    } finally {
      setTriggering(false);
    }
  }, [messageForError]);

  return { lastReport, failure, triggering, triggerSync };
}
