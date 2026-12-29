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

/** The ids of all the sections that were in it while this is shown: one of them that is not
 *  in it now was deleted. */
export function useSeenSections(listed: ListedSections | undefined): ReadonlySet<string> {
  const [seen, setSeen] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => {
    const ids = listed?.sections.map(({ id }) => id) ?? [];
    setSeen((had) => (ids.every((id) => had.has(id)) ? had : new Set([...had, ...ids])));
  }, [listed]);
  return seen;
}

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
