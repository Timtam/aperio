// What the host keeps under a key, as a frontend shows it.
//
// Several places may show the same thing: they all show one copy of it. A change
// shows at once, and what the host answers is what stands then; one it does not
// store shows as it was. What nobody shows any more is forgotten, and read anew
// the next time.

import { onHostEvent } from './hostEvents';

/** What is kept under one key. The same object until it is another. */
export interface Look<T> {
  /** `undefined` until it was read, or where it cannot be. */
  readonly value: T | undefined;
  /** Whether it is still being read for the first time. */
  readonly loading: boolean;
}

export interface Kept<T> {
  /** What is to be shown for `key`. */
  look(key: string): Look<T>;
  /** Show these keys, and hear when one of them is another. Answers how to stop. */
  watch(keys: readonly string[], listener: () => void): () => void;
  /** Goes up whenever one of the things shown becomes another. */
  version(): number;
  /** Show `guess` of what is kept, and have it stored; `store` answers what is kept
   *  then. Changes of one key are stored in the order they were made. */
  change(key: string, guess: (now: T) => T, store: () => Promise<T>): Promise<T>;
  /** Once what was changed so far is stored, or was refused. */
  settled(key: string): Promise<void>;
}

interface Entry<T> {
  look: Look<T>;
  /** What the host said last. */
  stored: T | undefined;
  /** How many changes it has not answered yet. */
  waiting: number;
  turn: Promise<unknown>;
  listeners: Set<() => void>;
}

const LOADING: Look<never> = { value: undefined, loading: true };

export function kept<T>(read: (key: string) => Promise<T>): Kept<T> {
  const entries = new Map<string, Entry<T>>();
  let version = 0;
  let stopFollowing = () => {};

  const show = (entry: Entry<T>, value: T | undefined) => {
    const { look } = entry;
    if (!look.loading && JSON.stringify(look.value) === JSON.stringify(value)) return;
    entry.look = { value, loading: false };
    version += 1;
    for (const listener of [...entry.listeners]) listener();
  };

  const entryOf = (key: string): Entry<T> => {
    let entry = entries.get(key);
    if (entry === undefined) {
      const turn = Promise.resolve();
      entry = { look: LOADING, stored: undefined, waiting: 0, turn, listeners: new Set() };
      if (entries.size === 0) {
        // Another device changed something: which of it is shown here is soon read.
        stopFollowing = onHostEvent('settings', () => {
          for (const [each, its] of entries) load(each, its);
        });
      }
      entries.set(key, entry);
    }
    return entry;
  };

  const forget = (key: string, entry: Entry<T>) => {
    if (entry.listeners.size > 0 || entry.waiting > 0 || entries.get(key) !== entry) return;
    entries.delete(key);
    if (entries.size === 0) stopFollowing();
  };

  const inTurn = <R>(entry: Entry<T>, work: () => Promise<R>): Promise<R> => {
    const run = entry.turn.then(work);
    entry.turn = run.catch(() => undefined);
    return run;
  };

  function load(key: string, entry: Entry<T>): void {
    void inTurn(entry, async () => {
      try {
        entry.stored = await read(key);
      } catch (err) {
        // What was read before stays.
        console.error(`what is kept for ${key} cannot be read`, err);
      }
      if (entry.waiting === 0) show(entry, entry.stored);
    });
  }

  return {
    look: (key) => entries.get(key)?.look ?? LOADING,
    version: () => version,
    settled: async (key) => void (await entries.get(key)?.turn),
    watch(keys, listener) {
      const watched = keys.map((key) => [key, entryOf(key)] as const);
      for (const [key, entry] of watched) {
        entry.listeners.add(listener);
        if (entry.look.loading) load(key, entry);
      }
      return () => {
        for (const [, entry] of watched) entry.listeners.delete(listener);
        // Whoever watches others from now on may watch these again at once.
        queueMicrotask(() => {
          for (const [key, entry] of watched) forget(key, entry);
        });
      };
    },
    change(key, guess, store) {
      const entry = entryOf(key);
      entry.waiting += 1;
      // Of what was never read there is nothing to guess from.
      if (entry.look.value !== undefined) show(entry, guess(entry.look.value));
      return inTurn(entry, async () => {
        try {
          entry.stored = await store();
          return entry.stored;
        } finally {
          entry.waiting -= 1;
          if (entry.waiting === 0) show(entry, entry.stored);
          forget(key, entry);
        }
      });
    },
  };
}
