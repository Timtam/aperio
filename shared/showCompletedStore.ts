/** The task lists whose completed tasks stay in the calendar; only `true` is kept. */
export type ShowCompletedMap = Readonly<Record<string, boolean>>;

const PREF_KEY = 'tasks.showCompletedInCalendar';

/**
 * Per-task-list "show completed tasks in calendar views" preference, over the app's
 * device-local `user_prefs`.
 *
 * The calendar hides completed tasks by default — once a row is checked off, the user
 * usually wants it out of the way. Some prefer to keep them visible as a sense of
 * progress, and tasks from different sources have different cadences, so it is said per
 * list. The dedicated Tasks view always shows everything.
 *
 * One store for every consumer, not per-component state, so a toggle reaches the
 * calendar at once. It reads the preference once and writes ONLY on a toggle, never
 * after reading: a view that wrote its freshly read copy back clobbered a value just
 * set, and a failed read would have wiped the saved ones.
 */
export function showCompletedStore(
  read: (key: string) => Promise<string | null>,
  write: (key: string, value: string) => Promise<unknown>,
) {
  let map: ShowCompletedMap = {};
  let loaded = false;
  let loading: Promise<void> | null = null;
  const listeners = new Set<(map: ShowCompletedMap) => void>();

  // A fresh object every time, so that what is remembered over it runs again.
  const notify = () => {
    for (const listener of listeners) listener({ ...map });
  };

  function load(): Promise<void> {
    if (loaded) return Promise.resolve();
    loading ??= read(PREF_KEY)
      .then((raw) => {
        const parsed: unknown = raw ? JSON.parse(raw) : null;
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
          map = parsed as ShowCompletedMap;
        }
      })
      // Not to be read, or no JSON: completed tasks are hidden everywhere.
      .catch(() => undefined)
      .finally(() => {
        loaded = true;
        loading = null;
        notify();
      });
    return loading;
  }

  return {
    current: (): ShowCompletedMap => ({ ...map }),
    /** Hear of every change, the first read included; the returned function stops it. */
    subscribe(listener: (map: ShowCompletedMap) => void): () => void {
      listeners.add(listener);
      void load();
      return () => {
        listeners.delete(listener);
      };
    },
    /** Flip the preference for one list and keep it. */
    toggle(listId: string): void {
      const { [listId]: shown, ...others } = map;
      map = shown === true ? others : { ...map, [listId]: true };
      void write(PREF_KEY, JSON.stringify(map));
      notify();
    },
  };
}
