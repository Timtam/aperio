import {
  currentUserMemo,
  currentUsersByList,
  sameCurrentUsers,
  type TaskUser,
} from '@aperio/shared';
import { useEffect, useMemo, useState } from 'react';

import { taskCurrentUser } from '../api/client';

// The connected user ("me") for a task list's account, used to split /
// filter tasks by ownership and by the task editor: the shared memo
// (`@aperio/shared` currentUserMemo) over the phone's command. Local /
// non-assignable backends resolve to `null` and the dependent features stay
// inert there. The mobile twin of the desktop src/state/currentUser.

const memo = currentUserMemo(taskCurrentUser);

/** Aperio's own read of the connected user for `listId`'s account (the views,
 *  the day start): memoized for the session; a waiting account with nothing
 *  noted answers `null` without being asked (stage 1b-1b-5a). */
export const currentUserForList = memo.forList;

/** Your own person for each of `listIds`, read so. */
export const currentUsersForLists = (listIds: readonly string[]) =>
  currentUsersByList(memo, listIds);

/** Your own person for the list of each of `tasks`, as a lookup, for the ownership
 *  filter: only your own tasks and nobody's are counted or acted on; a colleague's
 *  task is theirs to handle (DESIGN §9.7). */
export async function meForTasks(
  tasks: readonly { list_id: string }[],
): Promise<(listId: string) => TaskUser | null> {
  const me = await currentUsersForLists([...new Set(tasks.map((task) => task.list_id))]);
  return (listId) => me[listId] ?? null;
}

/** The connected user for the task editor, which the user opened: asks every
 *  time (G14) and tells the views a person it finds; a failure keeps what the
 *  memo knew. Never rejects. */
export const currentUserForOpened = memo.forOpened;

/** Map `list_id → connected user` for the lists the given tasks belong to,
 *  populated lazily. Re-reads when the SET of lists changes, and when the memo
 *  says a list's answer may have changed (a person the user's own act found,
 *  which also re-reads the lists that answered busy or failed; a busy answer
 *  that stood its time), not on every render. Absent / null
 *  entries mean "no identity" (local lists) or nobody known yet. */
export function useCurrentUserByList(
  tasks: readonly { list_id: string }[],
): Record<string, TaskUser | null> {
  const [map, setMap] = useState<Record<string, TaskUser | null>>({});
  const [round, setRound] = useState(0);
  // A stable string key of the distinct list ids so the effect only re-runs
  // when the lists actually change (list ids never contain a newline).
  const signature = useMemo(
    () =>
      Array.from(new Set(tasks.map((task) => task.list_id)))
        .sort()
        .join('\n'),
    [tasks],
  );
  useEffect(() => {
    const ids = new Set(signature ? signature.split('\n') : []);
    return memo.subscribe((listId) => {
      if (ids.has(listId)) setRound((n) => n + 1);
    });
  }, [signature]);
  useEffect(() => {
    let cancelled = false;
    void currentUsersByList(memo, signature ? signature.split('\n') : []).then((next) => {
      if (!cancelled) setMap((prev) => (sameCurrentUsers(prev, next) ? prev : next));
    });
    return () => {
      cancelled = true;
    };
  }, [signature, round]);
  return map;
}
