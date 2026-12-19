import { useEffect, useMemo, useState } from 'react';

import { compareMachineStrings } from '@aperio/shared';

import { getTasks } from '../api/client';
import type { Task } from '../api/types';
import { useCalendarStore } from './calendarStoreContext';
import { useDialogState } from './dialogStateContext';

/**
 * Pull tasks from every selected task list and return the aggregated list.
 *
 * Mirrors the shape of `useEvents` — same fan-out strategy, same
 * per-container retention policy. Sorting key: tasks with a concrete
 * scheduled date come first (ordered by date), tasks with only a
 * deadline next, undated tasks last.
 *
 * Stale-while-revalidate cache: see `useEvents` for the full rationale.
 * The aggregate entry is KEPT across `dataVersion` bumps and served
 * stale while the refetch runs (the contract useEvents documents — an
 * earlier version wiped the whole cache on every bump, which turned each
 * of the many app-start bumps into a cold refetch and let a shrunken
 * batch replace a fuller one). A per-list layer additionally retains
 * each list's last successful batch, so a transiently failing list keeps
 * its previous tasks on screen instead of shrinking the aggregate — and
 * with it the day-entry count screen readers announce.
 *
 * The version guard is still monotonic: a refetch that resolves late,
 * carrying a superseded `dataVersion`, is dropped so it can't overwrite
 * post-mutation data with a pre-mutation snapshot.
 */

type CacheKey = string;

const tasksCache = new Map<CacheKey, Task[]>();
/** Last successful batch per task-list id (see `perCalendarCache`). */
const perListCache = new Map<string, Task[]>();
/** Highest dataVersion any effect run has seen — stale-write fence. */
let latestVersion = -1;

function cacheGet(key: CacheKey): Task[] | undefined {
  return tasksCache.get(key);
}

function cacheSet(key: CacheKey, version: number, tasks: Task[]): void {
  // Drop a write from a superseded refetch: its batch predates a mutation that
  // already bumped the version, so it must not overwrite the current data.
  if (version < latestVersion) return;
  tasksCache.set(key, tasks);
}

/** Test-only escape hatch — wipes the caches so each test starts clean. */
export function __resetTasksCacheForTests(): void {
  tasksCache.clear();
  perListCache.clear();
  latestVersion = -1;
}

export function useTasks() {
  const { selectedTaskListIds, taskLists, taskListsLoading } =
    useCalendarStore();
  const { dataVersion } = useDialogState();

  const idsKey = useMemo(
    () => [...selectedTaskListIds].sort().join(' '),
    [selectedTaskListIds],
  );

  // Key-tagged state, derived from the cache during render when the key
  // changed — same reason as useEvents: the effect re-seeds AFTER the
  // render, so the render in between would otherwise show the previous
  // selection's tasks (and their day counts) under the new one.
  const [state, setState] = useState<{
    key: CacheKey;
    tasks: Task[];
    loading: boolean;
    fetchedVersion: number;
  }>(() => seedFromCache(idsKey));
  const current = state.key === idsKey ? state : seedFromCache(idsKey);

  useEffect(() => {
    let cancelled = false;
    if (dataVersion > latestVersion) latestVersion = dataVersion;

    const cached = cacheGet(idsKey);
    // `prev` back when nothing changed keeps React's bail-out (see useEvents).
    if (cached) {
      setState((prev) =>
        prev.key === idsKey && prev.tasks === cached && !prev.loading
          ? prev
          : {
              key: idsKey,
              tasks: cached,
              loading: false,
              fetchedVersion: prev.key === idsKey ? prev.fetchedVersion : -1,
            },
      );
    } else {
      setState((prev) =>
        prev.key === idsKey
          ? prev.loading
            ? prev
            : { ...prev, loading: true }
          : { key: idsKey, tasks: [], loading: true, fetchedVersion: -1 },
      );
    }

    // Wait only for the TASK-LIST catalog before deciding anything else —
    // not the whole store. Tasks don't need calendars or contacts, so a
    // slow calendar enumeration must not delay the task view's first paint.
    if (taskListsLoading) return;

    const ids = [...selectedTaskListIds];
    if (ids.length === 0) {
      setState({ key: idsKey, tasks: [], loading: false, fetchedVersion: dataVersion });
      cacheSet(idsKey, dataVersion, []);
      return;
    }

    Promise.all(
      ids.map((id) =>
        getTasks(id).then(
          (batch) => {
            if (dataVersion >= latestVersion) perListCache.set(id, batch);
            return batch;
          },
          (err) => {
            // A transient per-list failure keeps the list's last known
            // batch instead of shrinking the aggregate (same policy as
            // useEvents' per-calendar retention).
            console.warn('get_tasks failed for list', id, err);
            return perListCache.get(id) ?? ([] as Task[]);
          },
        ),
      ),
    ).then((batches) => {
      // `cancelled` covers the effect re-running; the version check additionally
      // drops a fetch that a newer bump superseded mid-flight (the calendar
      // views churn dataVersion via background event refreshes, widening this
      // window) so a stale read can't replace the fresh task set.
      if (cancelled || dataVersion < latestVersion) return;
      const flat = batches.flat();
      flat.sort(taskOrder);
      // Cache even a failure-patched aggregate — it IS what is displayed
      // (holes are patched from each list's last known batch) and is
      // strictly newer than the frozen entry; keeping the old entry made
      // every later bump repaint outdated data first while a list failed.
      cacheSet(idsKey, dataVersion, flat);
      setState({ key: idsKey, tasks: flat, loading: false, fetchedVersion: dataVersion });
    });

    return () => {
      cancelled = true;
    };
    // selectedTaskListIds intentionally omitted — `idsKey` is the
    // stable projection.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [taskListsLoading, idsKey, dataVersion]);

  const taskListById = useMemo(() => {
    const map = new Map<string, (typeof taskLists)[number]>();
    taskLists.forEach((l) => map.set(l.id, l));
    return map;
  }, [taskLists]);

  return {
    tasks: current.tasks,
    loading: current.loading,
    taskListById,
    fetchedVersion: current.fetchedVersion,
  };
}

/** The hook state a key starts from: the cached batch (loaded), or empty
 *  and loading. Pure cache read — safe to call during render. The cached
 *  rows may predate the current `dataVersion`: `fetchedVersion` is the one
 *  whose fetch last landed in this hook, -1 before any (as on the phone). */
function seedFromCache(key: CacheKey): {
  key: CacheKey;
  tasks: Task[];
  loading: boolean;
  fetchedVersion: number;
} {
  const cached = cacheGet(key);
  return { key, tasks: cached ?? [], loading: cached === undefined, fetchedVersion: -1 };
}

function taskOrder(a: Task, b: Task): number {
  // Bucket: 0 = has scheduled date, 1 = has deadline only, 2 = neither.
  const bucketA = a.scheduled_date ? 0 : a.deadline_date ? 1 : 2;
  const bucketB = b.scheduled_date ? 0 : b.deadline_date ? 1 : 2;
  if (bucketA !== bucketB) return bucketA - bucketB;

  const dateA = a.scheduled_date ?? a.deadline_date ?? '';
  const dateB = b.scheduled_date ?? b.deadline_date ?? '';
  if (dateA !== dateB) return compareMachineStrings(dateA, dateB);

  return compareMachineStrings(a.created_at, b.created_at);
}
