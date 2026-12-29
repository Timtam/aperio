import { useEffect, useMemo, useState } from 'react';
import {
  listedSections,
  sectionColorMap,
  sectionsByList,
  type LabelsById,
  type ListedSections,
  type Look,
  type Section,
  type Task,
} from '@aperio/shared';

import { useAllKept, useKept } from './useKept';

// The sections of task lists, as this app shows them (`shared/sections.ts`).

/** The sections of one list, and why some are missing; of no list nothing. */
export const useListedSections = (listId: string | null): Look<ListedSections> =>
  useKept(listedSections, listId || null);

/** The ids of all the sections this list had while it was shown here: one of them that it
 *  does not have now was deleted. */
export function useSeenSections(
  listId: string,
  listed: ListedSections | undefined,
): ReadonlySet<string> {
  // By list: two servers may give their sections the same ids.
  const [seen, setSeen] = useState<Readonly<Record<string, ReadonlySet<string>>>>({});
  useEffect(() => {
    const ids = listed?.sections.map(({ id }) => id) ?? [];
    setSeen((all) => {
      const had = all[listId] ?? NONE;
      if (ids.every((id) => had.has(id))) return all;
      return { ...all, [listId]: new Set([...had, ...ids]) };
    });
  }, [listId, listed]);
  return seen[listId] ?? NONE;
}
const NONE: ReadonlySet<string> = new Set();

/** The sections of every list these tasks are in, as far as they are known, by list. */
export function useSectionsOfTasks(tasks: readonly Task[]): Record<string, Section[]> {
  const listIds = useMemo(() => [...new Set(tasks.map((task) => task.list_id))].sort(), [tasks]);
  const look = useAllKept(listedSections, listIds);
  return useMemo(() => sectionsByList(listIds, look), [listIds, look]);
}

/** The colour of each of them: what a task takes that has none of its own. */
export function useSectionColors(
  tasks: readonly Task[],
  labelsById: LabelsById,
): Map<string, string> {
  const sections = useSectionsOfTasks(tasks);
  return useMemo(
    () => sectionColorMap(Object.values(sections).flat(), labelsById),
    [sections, labelsById],
  );
}
