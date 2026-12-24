import { waitingWords } from '@aperio/shared';

import { listAccounts } from '../api/accounts';
import { pendingChanges } from '../api/pendingChanges';

/** What a save or a deletion that waits adds to an action's announcement: one
 *  announcement, as a second would cut the first off. Mirrors the desktop. */
export const { withWaiting, deletedOrWaiting, followingDeletedOrWaiting } = waitingWords(async () => {
  const [list, accounts] = await Promise.all([pendingChanges(), listAccounts()]);
  return { list, accounts };
});
