// Your own person ("me") per task list, remembered for the session: both
// apps' `currentUser` modules are this memo over their own command. It is
// used to self-assign on a status change and to tell your tasks from the
// others'. The rule of when the host asks a waiting account lives in the core
// (`host_core::cache::own_person`, `Lookup::for_task_user`); this only says
// which callers are the user's own act and how long an answer stands.

import { isProviderBusy } from './eventWriteError';
import type { StatusesWritten } from './generated/StatusesWritten';
import type { TaskUser } from './generated/TaskUser';

/** How long a first busy answer stands before the views ask again: a
 *  minute. A waiting account with nothing noted answers busy without asking
 *  anyone; a busy provider that named no wait is asked again, and each busy
 *  answer in a row doubles the wait, up to {@link BUSY_ANSWER_STANDS_AT_MOST_MS}. */
export const BUSY_ANSWER_STANDS_MS = 60_000;

/** The longest a busy answer stands: an hour, as the longest wait the
 *  account gate keeps (G12). */
export const BUSY_ANSWER_STANDS_AT_MOST_MS = 60 * 60_000;

/** Asks the host for your own person at `listId`'s account; `opened`: the
 *  user opened or pressed something, which asks even a waiting account where
 *  nothing is noted (G14). */
export type AskCurrentUser = (listId: string, opened: boolean) => Promise<TaskUser | null>;

/** Reads your own person for a list. */
export type CurrentUserRead = (listId: string) => Promise<TaskUser | null>;

export interface CurrentUserMemo {
  /** Aperio's own read (the views, the day start, the badge, the widget):
   *  memoized for the session, a failure as `null`. A list with no identity
   *  is `null`. A busy answer is `null` too, and stands until its timer
   *  says the views may ask again. A busy or failed answer is also asked
   *  again once the user's own act finds a person the memo did not know. */
  forList(listId: string): Promise<TaskUser | null>;
  /** A status change the user made while self-assign is on: the remembered
   *  person, and where none is known, asks as the user's own act (G14), every
   *  press anew; {@link oncePerPress} keeps it to one ask for all the writes
   *  of one press. A list the host said has nobody is not asked again. Never
   *  rejects; a failure is the person the memo knew, if any. */
  forPress(listId: string): Promise<TaskUser | null>;
  /** What the user opened (the task editor): asks every time, as the user's
   *  own act, and remembers the answer. Never rejects; a failure is the
   *  person the memo knew, if any, and leaves the memo as it was. */
  forOpened(listId: string): Promise<TaskUser | null>;
  /** Calls `listener` with a list whose answer may have changed: a person
   *  the user's own act found (then also every list that answered busy or
   *  failed, or does so later from a read under way then, as the person
   *  belongs to the account and the host now knows it), or a busy answer
   *  that stood its time. Returns the unsubscribe. */
  subscribe(listener: (listId: string) => void): () => void;
}

interface Entry {
  answer: Promise<TaskUser | null>;
  /** How it came out, once it did: a person or nobody, another failure,
   *  or busy. */
  state?: 'answered' | 'failed' | 'busy';
  /** The answer, once `state` is `answered`. */
  user?: TaskUser | null;
  /** Why the next read asks again: a busy answer stood its time (`timer`),
   *  or the user's own act found a person the memo did not know (`found`). */
  stale?: 'timer' | 'found';
  /** Busy answers in a row for this list, counting this one; a read a found
   *  person brought forward does not count again. */
  busyInARow: number;
}

/** How long the `n`-th busy answer in a row stands. */
function busyStands(n: number): number {
  return Math.min(BUSY_ANSWER_STANDS_MS * 2 ** (n - 1), BUSY_ANSWER_STANDS_AT_MOST_MS);
}

/** Every memo of this app, for {@link notePersonFound}. */
const memos = new Set<() => void>();

/** Tells the memos what a request to the core found out on the way: it asks
 *  who you are itself, and an account it had to ask is known since. What they
 *  had no answer for is asked again. */
export function notePersonFound({ person_found: found }: StatusesWritten): void {
  if (found) for (const askAgain of [...memos]) askAgain();
}

export function currentUserMemo(ask: AskCurrentUser): CurrentUserMemo {
  const entries = new Map<string, Entry>();
  const listeners = new Set<(listId: string) => void>();
  const tell = (listId: string) => {
    for (const listener of [...listeners]) listener(listId);
  };
  /** How many people the user's own acts found that the memo did not know. */
  let found = 0;
  /** The host noted an account's person: every list the views asked that
   *  answered busy or failed asks again, and the account's lists take it. A
   *  read still under way finishes first (`broughtForward`). Returns the lists
   *  to {@link tell}. */
  const askAgain = (): string[] => {
    found += 1;
    const again: string[] = [];
    for (const [id, entry] of entries) {
      if (entry.stale || (entry.state !== 'busy' && entry.state !== 'failed')) continue;
      entry.stale = 'found';
      again.push(id);
    }
    return again;
  };
  memos.add(() => {
    for (const id of askAgain()) tell(id);
  });
  /** Aperio's own read, which a waiting account answers without asking. */
  const listRead = (listId: string): Entry => {
    const before = entries.get(listId);
    const foundBefore = found;
    const entry: Entry = { answer: Promise.resolve(null), busyInARow: 0 };
    // A read that was under way when the user's own act found a person, and
    // came back without one, asks again at once, as a settled one would.
    const broughtForward = () => {
      if (found === foundBefore || entries.get(listId) !== entry || entry.stale) return false;
      entry.stale = 'found';
      tell(listId);
      return true;
    };
    entry.answer = ask(listId, false).then(
      (user) => {
        entry.state = 'answered';
        entry.user = user;
        return user;
      },
      (err: unknown) => {
        if (!isProviderBusy(err)) {
          entry.state = 'failed';
          broughtForward();
          return null;
        }
        entry.state = 'busy';
        entry.busyInARow =
          before?.state === 'busy' ? before.busyInARow + (before.stale === 'found' ? 0 : 1) : 1;
        if (broughtForward()) return null;
        // This timer ends the wait, not the clock, so a clock set back does
        // not keep a view on nobody. It keeps no process alive.
        const timer = setTimeout(() => {
          if (entries.get(listId) !== entry || entry.stale) return;
          entry.stale = 'timer';
          tell(listId);
        }, busyStands(entry.busyInARow)) as unknown as { unref?: () => void };
        timer.unref?.();
        return null;
      },
    );
    entries.set(listId, entry);
    return entry;
  };
  /** The user's own act, which asks even a waiting account (G14). Only an
   *  answer is remembered: a failure leaves the memo as it was and answers
   *  the person it knew, if any. */
  const userRead = async (listId: string): Promise<TaskUser | null> => {
    let user: TaskUser | null;
    try {
      user = await ask(listId, true);
    } catch {
      const known = entries.get(listId);
      return known ? known.answer : null;
    }
    const before = entries.get(listId);
    const knew = before?.state === 'answered' ? (before.user?.id ?? null) : undefined;
    entries.set(listId, {
      answer: Promise.resolve(user),
      state: 'answered',
      user,
      busyInARow: 0,
    });
    if (knew === (user?.id ?? null)) return user;
    for (const id of [listId, ...(user ? askAgain() : [])]) tell(id);
    return user;
  };
  return {
    forList(listId) {
      const known = entries.get(listId);
      if (known && !known.stale) return known.answer;
      return listRead(listId).answer;
    },
    async forPress(listId) {
      const known = entries.get(listId);
      if (known) {
        const user = await known.answer;
        if (known.state === 'answered') return user;
      }
      return userRead(listId);
    },
    forOpened: userRead,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

/** One press's reads of your person: each list asked at most once, however
 *  many tasks the press writes (a check-off's subtasks and parents, the
 *  editor's task and its family). */
export function oncePerPress(read: CurrentUserRead): CurrentUserRead {
  const asked = new Map<string, Promise<TaskUser | null>>();
  return (listId) => {
    let answer = asked.get(listId);
    if (!answer) {
      answer = read(listId);
      asked.set(listId, answer);
    }
    return answer;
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
