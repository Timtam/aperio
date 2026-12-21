// Your own person ("me") per task list, remembered for the session: both
// apps' `currentUser` modules are this memo over their own command. It is
// used to self-assign on a status change and to tell your tasks from the
// others'. The rule of when the host asks a waiting account lives in the core
// (`host_core::cache::own_person`, `Lookup::for_task_user`); this only says
// which callers are the user's own act and how long an answer stands.

import { isProviderBusy } from './eventWriteError';
import type { TaskUser } from './generated/TaskUser';

/** How long a busy answer stands before a view asks again: a minute, as
 *  automatic rounds less than a minute apart count once (decision 271). A
 *  waiting account with nothing noted answers busy without asking anyone;
 *  a busy provider that named no wait is asked at most this often. */
export const BUSY_ANSWER_STANDS_MS = 60_000;

/** Asks the host for your own person at `listId`'s account; `opened`: the
 *  user opened or pressed something, which asks even a waiting account where
 *  nothing is noted (G14). */
export type AskCurrentUser = (listId: string, opened: boolean) => Promise<TaskUser | null>;

export interface CurrentUserMemo {
  /** Aperio's own read (the views, the day start, the badge): memoized for
   *  the session, a failure as `null`. A list with no identity is `null`. A
   *  busy answer is `null` too, and the next call after
   *  {@link BUSY_ANSWER_STANDS_MS} asks again. */
  forList(listId: string): Promise<TaskUser | null>;
  /** What the user pressed (checking off or starting a task): the
   *  remembered person, and where none is known, asks as the user's own act
   *  and remembers the answer (G14). Never rejects. */
  forPress(listId: string): Promise<TaskUser | null>;
  /** What the user opened (the task editor): asks every time, as the user's
   *  own act, and remembers a person it finds. Rejects as the host did. */
  forOpened(listId: string): Promise<TaskUser | null>;
  /** Calls `listener` with a list whose answer may have changed: a person
   *  the user's own act found, or a busy answer that stood its time.
   *  Returns the unsubscribe. */
  subscribe(listener: (listId: string) => void): () => void;
}

interface Entry {
  readonly answer: Promise<TaskUser | null>;
  /** When the host answered busy; unset for any other answer. */
  busyAt?: number;
}

export function currentUserMemo(
  ask: AskCurrentUser,
  // Looked up on each call, so a clock set later (a test's) is the one read.
  now: () => number = () => Date.now(),
): CurrentUserMemo {
  const entries = new Map<string, Entry>();
  const listeners = new Set<(listId: string) => void>();
  const tell = (listId: string) => {
    for (const listener of [...listeners]) listener(listId);
  };
  const remember = (listId: string, user: TaskUser) => {
    entries.set(listId, { answer: Promise.resolve(user) });
    tell(listId);
  };
  const forOpened = async (listId: string) => {
    const user = await ask(listId, true);
    if (user) remember(listId, user);
    return user;
  };
  return {
    forList(listId) {
      const known = entries.get(listId);
      if (known && (known.busyAt === undefined || now() - known.busyAt < BUSY_ANSWER_STANDS_MS)) {
        return known.answer;
      }
      const entry: { answer: Promise<TaskUser | null>; busyAt?: number } = {
        answer: ask(listId, false).catch((err: unknown) => {
          if (isProviderBusy(err)) {
            entry.busyAt = now();
            // Tell the views once the answer stood its time, so a view that
            // stays open asks again (a timer that keeps no process alive).
            const timer = setTimeout(() => tell(listId), BUSY_ANSWER_STANDS_MS) as unknown as {
              unref?: () => void;
            };
            timer.unref?.();
          }
          return null;
        }),
      };
      entries.set(listId, entry);
      return entry.answer;
    },
    async forPress(listId) {
      const known = await (entries.get(listId)?.answer ?? Promise.resolve(null));
      return known ?? forOpened(listId).catch(() => null);
    },
    forOpened,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

/** Your own person for each of `listIds`, as {@link CurrentUserMemo.forList}
 *  answers it (the views' map; absent and `null` mean nobody known). */
export async function currentUsersByList(
  memo: CurrentUserMemo,
  listIds: readonly string[],
): Promise<Record<string, TaskUser | null>> {
  const entries = await Promise.all(
    listIds.map(async (id) => [id, await memo.forList(id)] as const),
  );
  return Object.fromEntries(entries);
}

/** Whether two such maps name the same people, so a view that asked again
 *  keeps its map, and renders nothing anew, where nothing changed. */
export function sameCurrentUsers(
  a: Readonly<Record<string, TaskUser | null>>,
  b: Readonly<Record<string, TaskUser | null>>,
): boolean {
  const keys = Object.keys(a);
  return (
    keys.length === Object.keys(b).length &&
    keys.every((key) => key in b && (a[key]?.id ?? null) === (b[key]?.id ?? null))
  );
}
