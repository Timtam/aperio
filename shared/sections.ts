// The sections of task lists, as a frontend shows and writes them.
//
// The host answers them by name from what it keeps, and asks a provider only for a list
// that was never read. Whoever shows some hears when they are others: the host read them
// anew, another device changed them, or they were written here, which goes through the
// functions below.

import { coreDoor } from './core';
import { readFailureSentence } from './errors';
import type { HostCalls } from './generated/HostCalls';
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

/** Write a section of the list: once that is done, what is shown is what stands then. */
async function written<T>(list_id: string, write: () => Promise<T>): Promise<T> {
  let answer!: T;
  await listedSections.change(
    list_id,
    (now) => now,
    async () => {
      answer = await write();
      return read(list_id);
    },
  );
  return answer;
}

/** Create a section, on this device or at the provider of its list. Its colour is
 *  set apart ([`setSectionColor`]). */
export const createSection = (
  request: HostCalls['create_section']['arguments'],
): Promise<Section> =>
  written(request.list_id, () => hostCall('create_section', request));

/** Rename it. */
export const updateSection = (section: Section): Promise<Section> =>
  written(section.list_id, () => hostCall('update_section', { section }));

/** Delete it; its tasks stay, in no section. */
export const deleteSection = (id: string, list_id: string): Promise<void> =>
  written(list_id, () => hostCall('delete_section', { id, list_id }));

/** Give it a colour label, or none. One of a provider is coloured on this device alone. */
export const setSectionColor = (
  section_id: string,
  list_id: string,
  color_label_id: string | null,
): Promise<void> =>
  written(list_id, () =>
    hostCall('set_section_color', { section_id, list_id, color_label_id }),
  );

/** The section the picker of "Move or copy" starts at for the list `listId`, `''` for
 *  none: in its own list the one `task` is in. A section means nothing in another. */
export function sectionAtFirst(
  task: Pick<Task, 'list_id' | 'section_id'> | null,
  listId: string,
): string {
  return (task?.list_id === listId ? task.section_id : null) ?? '';
}
