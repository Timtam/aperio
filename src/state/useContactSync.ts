import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  onHostEvent,
  readFailureSentence,
  type ContactsSyncStatus,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';

import { getContactsSyncStatus, syncContactsNow } from '../api/client';
import { useDialogState } from './dialogStateContext';

/**
 * Frontend bridge to the backend contact sync — the external-data
 * refresh's passes, which read the address books (DESIGN.md §10.5,
 * `host_core::contact_sync`).
 *
 * Responsibilities:
 *
 *   - Hear the host's `contacts_synced` so the panel footer reflects the latest sync time without polling.
 *   - When a sync completes, bump the global `dataVersion` so
 *     `useContacts` (and any other contact-aware hook) drops its
 *     SWR cache and refetches via `get_contacts` — that's how
 *     the freshly-warmed adapter cache reaches the UI.
 *   - Expose `triggerSync(includeReadOnly?)` so the "Refresh"
 *     button can drive a manual pass.
 *
 * Mounting: render once at the top of the contacts view; the
 * event listener and initial status fetch run on mount and clean
 * up on unmount. The hook is intentionally cheap when the view
 * isn't visible — no contacts pages, no listener attached.
 */
export function useContactSync() {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  const [status, setStatus] = useState<ContactsSyncStatus | null>(null);
  const [triggering, setTriggering] = useState(false);

  // Initial pull so the footer renders the persisted timestamp
  // before the first event arrives. The backend hydrates the
  // status from `user_prefs.contacts.lastSyncedAt` so this works
  // after a restart too.
  useEffect(() => {
    let cancelled = false;
    getContactsSyncStatus()
      .then((s) => {
        if (!cancelled) setStatus(s);
      })
      .catch((err) => {
        console.warn('get_contacts_sync_status failed', err);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Hear every pass end.
  useEffect(() => {
    return onHostEvent('contacts_synced', (payload) => {
      setStatus((prev) => ({
        last_synced_at: payload.last_synced_at,
        // Still running when another pass follows at once (a "Sync
        // now" that waited behind this one).
        in_flight: payload.in_flight,
        // Same preserve-or-default pattern for the new pref —
        // the event doesn't carry it either; ContactsPanel
        // re-syncs against the next status fetch.
        include_read_only_on_sync:
          prev?.include_read_only_on_sync ?? false,
      }));
      // Bump the global data version so `useContacts` drops its
      // SWR cache. Adapter-side caches are now warm, so the
      // refetch is cheap.
      invalidateData();
    });
  }, [invalidateData]);

  /** Fire a manual sync pass. `includeReadOnly` is an explicit
   *  override: `true` / `false` force the choice for this one
   *  call, `undefined` defers to the persisted
   *  `contacts.includeReadOnlyOnSync` pref so manual + periodic
   *  passes match. Most call sites should omit the argument. */
  const triggerSync = useCallback(async (includeReadOnly?: boolean) => {
    setTriggering(true);
    // Optimistic in_flight flip so the spinner appears
    // immediately without waiting for the next status fetch.
    setStatus((prev) =>
      prev ? { ...prev, in_flight: true } : prev,
    );
    try {
      const ran = await syncContactsNow(includeReadOnly);
      if (!ran) {
        // The pass waits behind a running one; its
        // `contacts_synced` follows. Pull the status so the
        // spinner reflects the real state meanwhile.
        const fresh = await getContactsSyncStatus();
        setStatus(fresh);
      }
      // On success the `contacts_synced` listener will fire and
      // overwrite the status — nothing further to do here.
    } catch (err) {
      // The person asked for it: said, never only logged (decision 273).
      announce(readFailureSentence('views.contacts.syncFailed', err, t));
      // Roll the in_flight flag back so the user can retry.
      setStatus((prev) =>
        prev ? { ...prev, in_flight: false } : prev,
      );
    } finally {
      setTriggering(false);
    }
  }, [announce, t]);

  return {
    /** Latest sync status snapshot, or `null` while the initial
     *  fetch is still in flight. */
    status,
    /** True while a manual `triggerSync` call is awaiting the
     *  backend reply. Distinct from `status.in_flight` so the UI
     *  can debounce double-clicks even if the backend pass is
     *  already running from a parallel trigger. */
    triggering,
    triggerSync,
  };
}
