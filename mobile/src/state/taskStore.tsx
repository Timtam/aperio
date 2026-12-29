import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import { sortSections } from '@aperio/shared';
import type { ColorLabel, Section, TaskList } from '@aperio/shared';

import { listColorLabels } from '../api/colorLabels';
import { getSections, listTaskLists } from '../api/client';
import { useCacheReload } from './cacheObserver';
import { handOverVisibility } from './handOverVisibility';
import { overRead, withWrite, type SectionWrite } from './sectionWrites';
import { TaskStoreContext } from './taskStoreContext';
import { useShown } from './visibility';

/** A section write that landed, for the read after it (`loadSections`'
 *  `afterWrite`): the section as written, or the one removed. The desktop's
 *  twin is `CalendarStore`'s. */
export type { SectionWrite } from './sectionWrites';

/**
 * The mobile task store — the single context every task screen consumes.
 *
 * Collapses the desktop's two pieces into one: the `CalendarStore` task slice
 * (catalog + which lists are shown + sections cache) AND the `DialogState`
 * `dataVersion` invalidation counter. The desktop keeps `dataVersion` in the
 * dialog stack because that's where mutations close; mobile has navigation
 * instead of a dialog stack, so the counter lives here and the navigation /
 * view layers bump it the same way the desktop's `close()` did.
 */
export interface TaskStoreState {
  taskLists: TaskList[];
  selectedTaskListIds: ReadonlySet<string>;
  refreshTaskLists: () => Promise<void>;
  /** Cached sections per list id, filled lazily by `loadSections`. */
  sectionsByList: Record<string, Section[]>;
  /** Read one list's sections into the cache. After a section write that
   *  landed, `afterWrite` names it, and it shows until the list's refresh
   *  brings the provider's rows. */
  loadSections: (listId: string, afterWrite?: SectionWrite) => Promise<Section[]>;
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
  const [sectionsByList, setSectionsByList] = useState<
    Record<string, Section[]>
  >({});
  const [taskListsLoading, setTaskListsLoading] = useState(true);
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [dataVersion, setDataVersion] = useState(0);

  const invalidateData = useCallback(() => setDataVersion((v) => v + 1), []);

  const refreshTaskLists = useCallback(async () => setTaskLists(await listTaskLists()), []);

  useEffect(() => void handOverVisibility(), []);
  const shown = useShown('tasks', taskLists);

  const sectionsRef = useRef(sectionsByList);
  sectionsRef.current = sectionsByList;
  // The section writes that landed, per list, until a read shows them. The
  // host writes most through to the rows it keeps, but not a colour, nor
  // into a list it keeps no rows of (sectionWrites.ts): there its read serves
  // the rows from before until the refresh it starts lands, and a refresh a
  // busy provider turns away leaves them so. Laid over every read of the list,
  // not only the first (review round 15 of #128); a later write of the same
  // section takes the earlier one's place.
  const writtenRef = useRef<Record<string, SectionWrite[]>>({});
  // What the host served each list last, before any write is laid over it.
  const servedRef = useRef<Record<string, Section[]>>({});
  const loadSections = useCallback(async (listId: string, afterWrite?: SectionWrite) => {
    if (afterWrite) {
      writtenRef.current = {
        ...writtenRef.current,
        [listId]: withWrite(writtenRef.current[listId] ?? [], {
          ...afterWrite,
          before: servedRef.current[listId],
        }),
      };
    }
    // Sorted HERE, once — every screen that renders sections reads this cache
    // (the tasks screen, the task editor, the list editor), so a comparator
    // repeated per screen is one that ends up applied in most of them.
    let read: Section[];
    try {
      read = await getSections(listId);
      servedRef.current = { ...servedRef.current, [listId]: read };
    } catch (err) {
      if (!afterWrite) throw err;
      read = sectionsRef.current[listId] ?? [];
    }
    // What was written shows meanwhile, as on the desktop (277); a write the
    // read shows already is done with.
    const { rows, open } = overRead(read, writtenRef.current[listId] ?? []);
    writtenRef.current = { ...writtenRef.current, [listId]: open };
    const secs = sortSections(rows);
    setSectionsByList((prev) => ({ ...prev, [listId]: secs }));
    return secs;
  }, []);

  // A list's sections refreshed in the background: every list held is read
  // again, so a section written here, or elsewhere, shows as the provider
  // keeps it.
  const reloadSections = useCallback(() => {
    for (const listId of Object.keys(sectionsRef.current)) {
      void loadSections(listId).catch(() => {});
    }
  }, [loadSections]);
  useCacheReload('sections', reloadSections);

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
      sectionsByList,
      loadSections,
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
      sectionsByList,
      loadSections,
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
