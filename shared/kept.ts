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
  /** [`look`], as another function whenever one of the things shown is another. */
  now(): (key: string) => Look<T>;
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
  /** Whether it is to be read, and whether it is being read. */
  asked: boolean;
  reading: boolean;
  turn: Promise<unknown>;
  listeners: Set<() => void>;
}

const LOADING: Look<never> = { value: undefined, loading: true };

/** Hear when what is kept may be another: under one key, or under any. Answers how to
 *  stop. */
export type Following = (again: (key?: string) => void) => () => void;

/** Another device changed a setting: which of it is shown here is soon read. */
const settingsChange: Following = (again) => onHostEvent('settings', () => again());

export interface Keeping<T> {
  follow?: Following;
  /** Whether something is missing from it that the next one to show it asks for again. */
  lacks?: (value: T) => boolean;
}

export function kept<T>(
  read: (key: string) => Promise<T>,
  { follow = settingsChange, lacks = () => false }: Keeping<T> = {},
): Kept<T> {
  const entries = new Map<string, Entry<T>>();
  const lookOf = () => (key: string): Look<T> => entries.get(key)?.look ?? LOADING;
  let now = lookOf();
  let stopFollowing = () => {};

  const show = (entry: Entry<T>, value: T | undefined) => {
    const { look } = entry;
    if (!look.loading && JSON.stringify(look.value) === JSON.stringify(value)) return;
    entry.look = { value, loading: false };
    now = lookOf();
    for (const listener of [...entry.listeners]) listener();
  };

  const entryOf = (key: string): Entry<T> => {
    let entry = entries.get(key);
    if (entry === undefined) {
      const turn = Promise.resolve();
      entry = {
        look: LOADING,
        stored: undefined,
        waiting: 0,
        asked: false,
        reading: false,
        turn,
        listeners: new Set(),
      };
      if (entries.size === 0) {
        stopFollowing = follow((another) => {
          for (const [each, its] of entries) {
            if (another === undefined || another === each) load(each, its);
          }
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
    // What it waits for in the turn is read then.
    if (entry.asked) return;
    entry.asked = true;
    void inTurn(entry, async () => {
      entry.asked = false;
      entry.reading = true;
      try {
        entry.stored = await read(key);
      } catch (err) {
        // What was read before stays.
        console.error(`what is kept for ${key} cannot be read`, err);
      }
      entry.reading = false;
      if (entry.waiting === 0) show(entry, entry.stored);
    });
  }

  const isMissing = ({ look: { value }, reading }: Entry<T>) =>
    !reading && (value === undefined || lacks(value));

  return {
    look: (key) => now(key),
    now: () => now,
    settled: async (key) => void (await entries.get(key)?.turn),
    watch(keys, listener) {
      const watched = keys.map((key) => [key, entryOf(key)] as const);
      for (const [key, entry] of watched) {
        entry.listeners.add(listener);
        if (isMissing(entry)) load(key, entry);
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
