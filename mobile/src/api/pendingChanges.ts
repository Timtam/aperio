// The pending changes (DESIGN-write-operations.md §9.4.7), the mobile twin of
// the desktop's `pending_changes` commands: JSON passthrough over the cal-ffi
// bridge into the shared types. The rules are the core's.

import {
  hostCall,
  type PendingChange,
  type PendingChanges,
  type PendingNews,
} from '@aperio/shared';

/** What has not reached its provider yet, what needs you, and the last changes
 *  that are over. */
export const pendingChanges = async (): Promise<PendingChanges> =>
  hostCall('pending_changes');

/** What is over, or needs you, since this was last asked: each change once. */
export const pendingNews = async (): Promise<PendingNews[]> =>
  hostCall('pending_news');

/** Send a change now, whatever holds it. The change as it stands then; `null`
 *  where it is not there any more. */
export const retryPendingChange = async (id: string): Promise<PendingChange | null> =>
  hostCall('retry_pending_change', { id });

/** Drop a change. `false` where it is on its way or not there any more. */
export const discardPendingChange = (id: string): Promise<boolean> =>
  hostCall('discard_pending_change', { id });

/** Decide about a change that needs you: yours, or what the provider has. */
export const decidePendingChange = (id: string, keepMine: boolean): Promise<boolean> =>
  hostCall('decide_pending_change', { id, keep_mine: keepMine });

/** Stop sending the changes of an account, or go on. */
export const pausePendingChanges = (accountId: string, paused: boolean): Promise<void> =>
  hostCall('pause_pending_changes', { account_id: accountId, paused });
