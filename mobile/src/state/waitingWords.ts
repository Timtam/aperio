import { editorWords, statusWords, waitingWords } from '@aperio/shared';

import { listAccounts } from '../api/accounts';
import { pendingChanges } from '../api/pendingChanges';

const words = waitingWords(async () => {
  const [list, accounts] = await Promise.all([pendingChanges(), listAccounts()]);
  return { list, accounts };
});

/** What a save or a deletion that waits adds to an action's announcement: one
 *  announcement, as a second would cut the first off. Mirrors the desktop. */
export const { withWaiting, deletedOrWaiting, followingDeletedOrWaiting } = words;

/** What a status change, a new subtask and a deleted task say, with the tasks
 *  above and below them. */
export const { statusPressed, subtaskAdded, taskDeleted } = statusWords(words);

/** What a task's editor does once its save is through, and says about it. */
export const { editorSaved } = editorWords(words);
