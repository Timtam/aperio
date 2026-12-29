// Where appointments, tasks and contacts come from, as the apps list it
// (`cal_core::sources`): the accounts in their order, each with its calendars,
// its task lists below one another, and its address books.

import { coreDoor, coreRule } from './core';
import type { AccountOfSources } from './generated/AccountOfSources';
import type { AccountSources } from './generated/AccountSources';
import type { Source } from './generated/Source';

export type { AccountSources, Source };
export type { Shown } from './generated/Shown';
export type { SourceKind } from './generated/SourceKind';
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
  shown: (id: string) => boolean = () => true,
): AccountSources[] {
  // Only what is asked: a calendar's row says much more, and all of it would
  // be written out and read again.
  const row = ({ id, account_id, name, parent_id }: Container) => ({
    id,
    account_id,
    name,
    parent_id: parent_id ?? undefined,
    shown: shown(id),
  });
  return coreRule('source_tree', {
    accounts: accounts.map(({ id, display_name, holds_data }) => ({
      id,
      display_name,
      holds_data,
    })),
    calendars: calendars.map(row),
    task_lists: taskLists.map(row),
    contact_lists: contactLists.map(row),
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
