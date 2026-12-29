// Where appointments, tasks and contacts come from, as the apps list it
// (`cal_core::sources`): the accounts in their order, each with its calendars,
// its task lists below one another, and its address books.

import { coreDoor, coreRule } from './core';
import type { AccountOfSources } from './generated/AccountOfSources';
import type { AccountSources } from './generated/AccountSources';
import type { Source } from './generated/Source';
import type { SourceKind } from './generated/SourceKind';

export type { AccountSources, Source };
export type { HowMuchShown } from './generated/HowMuchShown';
export type { SourceSection } from './generated/SourceSection';

/** What is asked of a calendar, a task list or an address book. */
interface Container {
  id: string;
  account_id: string;
  name: string;
  parent_id?: string | null;
}

interface Containers {
  calendars?: readonly Container[];
  taskLists?: readonly Container[];
  contactLists?: readonly Container[];
}

export function sourceTree(
  accounts: readonly AccountOfSources[],
  { calendars = [], taskLists = [], contactLists = [] }: Containers,
  /** Asked with the kind: a calendar and a task list of one collection share an id. */
  shown: (kind: SourceKind, id: string) => boolean = () => true,
): AccountSources[] {
  // Only what is asked: a calendar's row says much more, and all of it would
  // be written out and read again.
  const rows = (kind: SourceKind, of: readonly Container[]) =>
    of.map(({ id, account_id, name, parent_id }) => ({
      id,
      account_id,
      name,
      parent_id: parent_id ?? undefined,
      shown: shown(kind, id),
    }));
  return coreRule('source_tree', {
    accounts: accounts.map(({ id, display_name, holds_data }) => ({
      id,
      display_name,
      holds_data,
    })),
    calendars: rows('calendars', calendars),
    task_lists: rows('tasks', taskLists),
    contact_lists: rows('contacts', contactLists),
    language: coreDoor().languageTag(),
  });
}

const idsOf = (sources: readonly Source[]): string[] =>
  sources.flatMap((source) => [source.id, ...idsOf(source.sources)]);

/** `rows` as the tree lists them, for a plain list. One whose account is not
 *  known (yet) stands at the end. */
export function inSourceOrder<T extends Container>(
  accounts: readonly AccountOfSources[],
  rows: readonly T[],
): T[] {
  // Which kind they are makes no difference to their order.
  const tree = sourceTree(accounts, { taskLists: rows });
  const ids = tree.flatMap((account) => account.sections).flatMap((part) => idsOf(part.sources));
  const place = new Map(ids.map((id, at) => [id, at]));
  const placeOf = (row: T) => place.get(row.id) ?? ids.length;
  return [...rows].sort((a, b) => placeOf(a) - placeOf(b));
}
