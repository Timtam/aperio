import { useCallback, useEffect, useState } from 'react';

import { onHostEvent, type CacheRefreshStatus } from '@aperio/shared';
import { getCacheRefreshStatus, refreshExternalCache } from '../api/client';

/**
 * Frontend bridge to the host's refresher of the external data
 * (CACHE-3, `host_core::cache::CacheRefresher`).
 *
 *   - Seeds from `get_cache_refresh_status` on mount so the toolbar
 *     indicator shows the persisted "last updated" before the first
 *     live event.
 *   - Hears `cache_refresh` (told at the start and end of every warm
 *     pass) to flip the spinner + advance the timestamp.
 *   - Exposes `refreshNow()` for the manual "refresh" button.
 *
 * The actual data invalidation (so views pick up freshly-warmed data)
 * is handled separately by `CacheSyncListener` via `cache_updated` —
 * this hook only drives the status surface.
 */
export function useCacheRefresh() {
  const [status, setStatus] = useState<CacheRefreshStatus | null>(null);

  useEffect(() => {
    let cancelled = false;
    getCacheRefreshStatus()
      .then((s) => {
        if (!cancelled) setStatus(s);
      })
      .catch((err) => {
        console.warn('get_cache_refresh_status failed', err);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => onHostEvent('cache_refresh', setStatus), []);

  /** Start a warm pass. Resolves `false` when the command itself was rejected,
   *  so the caller can say so rather than announce a success that never
   *  happened — the spinner going out looks identical either way. */
  const refreshNow = useCallback(async (): Promise<boolean> => {
    // Optimistic spinner flip so the button reacts immediately; the
    // backend's status event overwrites this a beat later.
    setStatus((prev) =>
      prev
        ? { ...prev, refreshing: true, outcome: null }
        : {
            refreshing: true,
            last_refreshed_at: null,
            total_targets: null,
            fetched_targets: null,
            outcome: null,
          },
    );
    try {
      await refreshExternalCache();
      return true;
    } catch (err) {
      console.warn('refresh_external_cache failed', err);
      setStatus((prev) => (prev ? { ...prev, refreshing: false } : prev));
      return false;
    }
  }, []);

  return {
    refreshing: status?.refreshing ?? false,
    lastRefreshedAt: status?.last_refreshed_at ?? null,
    /** Containers refreshed so far in the running pass, or null. */
    fetchedTargets: status?.fetched_targets ?? null,
    /** Total containers the running pass will refresh, or null. */
    totalTargets: status?.total_targets ?? null,
    /** What the passes that just ended left undone; only on the status that
     *  ended them, null otherwise. */
    outcome: status?.outcome ?? null,
    refreshNow,
  };
}
