// Your own person ("me") per task list, remembered for the session: both
// apps' `currentUser` modules are this memo over their own command. It is
// used to self-assign on a status change and to tell your tasks from the
// others'. The rule of when the host asks a waiting account lives in the core
// (`host_core::cache::own_person`, `Lookup::for_task_user`); this only says
// which callers are the user's own act and how long an answer stands.

import { isProviderBusy } from './eventWriteError';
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

export interface CurrentUserMemo {
  /** Aperio's own read (the views, the day start, the badge, the widget):
   *  memoized for the session, a failure as `null`. A list with no identity
   *  is `null`. A busy answer is `null` too, and stands until its timer
   *  says the views may ask again. */
  forList(listId: string): Promise<TaskUser | null>;
  /** A status change the user made while self-assign is on: the remembered
   *  person, and where none is known, asks as the user's own act (G14), once
   *  per answer: the further writes of the same press, and further presses
   *  while that answer stands, take it. A list the host said has nobody is
   *  not asked again. Never rejects. */
  forPress(listId: string): Promise<TaskUser | null>;
  /** What the user opened (the task editor): asks every time, as the user's
   *  own act, and remembers the answer. Never rejects; a failure is `null`. */
  forOpened(listId: string): Promise<TaskUser | null>;
  /** Calls `listener` with a list whose answer may have changed: a person
   *  the user's own act found (then every list, as the person belongs to the
   *  account and the host now knows it), or a busy answer that stood its
   *  time. Returns the unsubscribe. */
  subscribe(listener: (listId: string) => void): () => void;
}

interface Entry {
  answer: Promise<TaskUser | null>;
  /** How it came out, once it did: a person or nobody, another failure,
   *  or busy. */
  state?: 'answered' | 'failed' | 'busy';
  /** A busy answer that stood its time, or a busy or failed one that a
   *  person found for another list outdated: the next read asks again. */
  stale?: boolean;
  /** Busy answers in a row for this list, counting this one. */
  busyInARow: number;
  /** A press asked already while this answer stands. */
  pressed?: boolean;
}

/** How long the `n`-th busy answer in a row stands. */
function busyStands(n: number): number {
  return Math.min(BUSY_ANSWER_STANDS_MS * 2 ** (n - 1), BUSY_ANSWER_STANDS_AT_MOST_MS);
}

export function currentUserMemo(ask: AskCurrentUser): CurrentUserMemo {
  const entries = new Map<string, Entry>();
  const listeners = new Set<(listId: string) => void>();
  const tell = (listId: string) => {
    for (const listener of [...listeners]) listener(listId);
  };
  const read = (listId: string, opened: boolean): Entry => {
    const before = entries.get(listId);
    const entry: Entry = { answer: Promise.resolve(null), busyInARow: 0 };
    entry.answer = ask(listId, opened).then(
      (user) => {
        entry.state = 'answered';
        if (user && opened && entries.get(listId) === entry) {
          // The host noted the account's person: every list the views show
          // that got none asks again, and takes it.
          const ids = [...entries.keys()];
          for (const other of entries.values()) {
            if (other.state !== 'answered') other.stale = true;
          }
          for (const id of ids) tell(id);
        }
        return user;
      },
      (err: unknown) => {
        if (!isProviderBusy(err)) {
          entry.state = 'failed';
          return null;
        }
        entry.state = 'busy';
        entry.busyInARow = (before?.state === 'busy' ? before.busyInARow : 0) + 1;
        // Only this timer ends the wait, so a clock set back does not keep a
        // view on nobody. It keeps no process alive.
        const timer = setTimeout(() => {
          if (entries.get(listId) !== entry) return;
          entry.stale = true;
          tell(listId);
        }, busyStands(entry.busyInARow)) as unknown as { unref?: () => void };
        timer.unref?.();
        return null;
      },
    );
    entries.set(listId, entry);
    return entry;
  };
  return {
    forList(listId) {
      const known = entries.get(listId);
      if (known && !known.stale) return known.answer;
      return read(listId, false).answer;
    },
    async forPress(listId) {
      const known = entries.get(listId);
      if (known) {
        const user = await known.answer;
        if (user || known.state === 'answered' || (known.pressed && !known.stale)) return user;
      }
      const entry = read(listId, true);
      entry.pressed = true;
      return entry.answer;
    },
    forOpened: (listId) => read(listId, true).answer,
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
