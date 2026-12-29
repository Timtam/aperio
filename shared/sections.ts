// The sections of task lists, as a frontend shows and writes them.
//
// The host answers them by name from what it keeps, and asks a provider only for a list
// that was never read. Whoever shows some hears when they are others: the host read them
// anew, another device changed them, or they were written here, which
// `sectionsWritten` tells.

import { coreDoor } from './core';
import { readFailureSentence } from './errors';
import type { ListedSections } from './generated/ListedSections';
import type { Section } from './generated/Section';
import type { Task } from './generated/Task';
import { hostCall } from './hostCall';
import { onHostEvent } from './hostEvents';
import { kept, type Look } from './kept';

export type { ListedSections };

const read = (list_id: string): Promise<ListedSections> =>
  hostCall('list_sections', { list_id, language: coreDoor().languageTag() });

/** The sections of a list, by its id. */
export const listedSections = kept(read, {
  follow: (again) => {
    const unheard = [
      // No list is named where a whole dataset came.
      onHostEvent('cache_updated', ({ scope, container_id }) => {
        if (scope === 'sections') again(container_id || undefined);
      }),
      onHostEvent('sync_status', ({ report }) => {
        if (report && report.applied > 0) again();
      }),
    ];
    return () => unheard.forEach((stop) => stop());
  },
  lacks: ({ unread }) => unread !== null,
});

/** The sections of these lists, as far as they are known, by list. */
export function sectionsByList(
  listIds: readonly string[],
  look: (listId: string) => Look<ListedSections>,
): Record<string, Section[]> {
  const known: Record<string, Section[]> = {};
  for (const id of listIds) {
    const { value } = look(id);
    if (value) known[id] = value.sections;
  }
  return known;
}

/** Whether every section of the list is known: what is not among them is not in it. */
export const allSectionsKnown = (listed: ListedSections | undefined): boolean =>
  listed !== undefined && listed.unread === null;

/**
 * Whether the section `chosen` is not in its list any more, as one deleted on another
 * device. What is kept of a list may be older than its tasks, so the one a task came with
 * (`own`, in the list shown) is gone only where the list had it before (`seen`).
 */
export function isSectionGone(
  listed: ListedSections | undefined,
  chosen: string,
  { own, seen }: { own: string | null; seen: ReadonlySet<string> },
): boolean {
  if (chosen === '' || !allSectionsKnown(listed)) return false;
  if (listed?.sections.some(({ id }) => id === chosen)) return false;
  return chosen !== own || seen.has(chosen);
}

/** Said with a picker whose list could not be read, so that its "No section" is not taken
 *  for all there is. */
export const sectionsUnread = (
  listed: ListedSections | undefined,
  t: (key: string, values?: Record<string, unknown>) => string,
): string | null =>
  listed?.unread
    ? readFailureSentence('dialogs.task.section.unread', listed.unread, t)
    : null;

/** Read the sections of the list again: some were written here (`containerActions`). */
export const sectionsWritten = (list_id: string): Promise<ListedSections> =>
  listedSections.change(
    list_id,
    (now) => now,
    () => read(list_id),
  );

/** The section the picker of "Move or copy" starts at for the list `listId`, `''` for
 *  none: in its own list the one `task` is in. A section means nothing in another. */
export function sectionAtFirst(
  task: Pick<Task, 'list_id' | 'section_id'> | null,
  listId: string,
): string {
  return (task?.list_id === listId ? task.section_id : null) ?? '';
}
