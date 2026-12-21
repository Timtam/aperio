import { useEffect, useMemo, useState } from 'react';

import { currentUserMemo, currentUsersByList, sameCurrentUsers } from '@aperio/shared';

import type { TaskUser } from '../api/types';
import { taskCurrentUser } from '../api/client';

// The connected user ("me") for a task list's account, used to self-assign on
// status change and to split / filter tasks by ownership: the shared memo
// (`@aperio/shared` currentUserMemo) over the desktop's command. Local /
// non-assignable backends resolve to `null` and the dependent features stay
// inert there. The phone's twin is mobile/src/state/currentUser.

const memo = currentUserMemo(taskCurrentUser);

/** Aperio's own read of the connected user for `listId`'s account (the views,
 *  the day start): memoized for the session; a waiting account with nothing
 *  noted answers `null` without being asked (stage 1b-1b-5a). */
export const currentUserForList = memo.forList;

/** The connected user for a status change the user made while self-assign is
 *  on: asks as the user's own act where nobody is known yet (G14), on every
 *  press; a press reads it through `oncePerPress`, so it asks each list once
 *  for all the tasks it writes. Never rejects. */
export const currentUserForPress = memo.forPress;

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
