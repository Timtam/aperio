import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';

import type { ColorLabel, TaskList } from '@aperio/shared';

import { listColorLabels } from '../api/colorLabels';
import { listTaskLists } from '../api/client';
import { useCacheReload } from './cacheObserver';
import { handOverVisibility } from './handOverVisibility';
import { TaskStoreContext } from './taskStoreContext';
import { useShown } from './visibility';

/**
 * The mobile task store — the single context every task screen consumes.
 *
 * Collapses the desktop's two pieces into one: the `CalendarStore` task slice
 * (catalog + which lists are shown) AND the `DialogState`
 * `dataVersion` invalidation counter. The desktop keeps `dataVersion` in the
 * dialog stack because that's where mutations close; mobile has navigation
 * instead of a dialog stack, so the counter lives here and the navigation /
 * view layers bump it the same way the desktop's `close()` did.
 */
export interface TaskStoreState {
  taskLists: TaskList[];
  selectedTaskListIds: ReadonlySet<string>;
  refreshTaskLists: () => Promise<void>;
  /** The app-wide colour-label palette (named + ad-hoc), so editors can offer a
   *  picker and rows can resolve a `color_label` id → its name. */
  colorLabels: ColorLabel[];
  refreshColorLabels: () => Promise<void>;
  taskListsLoading: boolean;
  /** Bumped on every mutation; `useTasks` keys its cache on it (full refetch). */
  dataVersion: number;
  invalidateData: () => void;
}

export function TaskStoreProvider({ children }: { children: ReactNode }) {
  const [taskLists, setTaskLists] = useState<TaskList[]>([]);
  const [taskListsLoading, setTaskListsLoading] = useState(true);
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [dataVersion, setDataVersion] = useState(0);

  const invalidateData = useCallback(() => setDataVersion((v) => v + 1), []);

  const refreshTaskLists = useCallback(async () => setTaskLists(await listTaskLists()), []);

  useEffect(() => void handOverVisibility(), []);
  const shown = useShown('tasks', taskLists);

  const refreshColorLabels = useCallback(async () => {
    setColorLabels(await listColorLabels());
  }, []);

  // Live-update on an external task-cache refresh: re-fetch the list set + bump
  // dataVersion so the task views (keyed on it via useTasks) re-read. The root
  // observer already announced it politely.
  const reloadFromCache = useCallback(() => {
    invalidateData();
    void refreshTaskLists().catch(() => {});
  }, [invalidateData, refreshTaskLists]);
  useCacheReload('tasks', reloadFromCache);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        await refreshTaskLists();
        // Best-effort — the palette is non-critical; a failure just means rows
        // render without colour-label names until the next refresh.
        await refreshColorLabels().catch(() => {});
      } finally {
        if (!cancelled) setTaskListsLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [refreshTaskLists, refreshColorLabels]);

  const value = useMemo<TaskStoreState>(
    () => ({
      taskLists,
      selectedTaskListIds: shown.ids,
      refreshTaskLists,
      colorLabels,
      refreshColorLabels,
      // Until it is known what is hidden, nothing is drawn: it would show for a moment.
      taskListsLoading: taskListsLoading || !shown.known,
      dataVersion,
      invalidateData,
    }),
    [
      taskLists,
      shown.ids,
      shown.known,
      refreshTaskLists,
      colorLabels,
      refreshColorLabels,
      taskListsLoading,
      dataVersion,
      invalidateData,
    ],
  );

  return (
    <TaskStoreContext.Provider value={value}>
      {children}
    </TaskStoreContext.Provider>
  );
}
