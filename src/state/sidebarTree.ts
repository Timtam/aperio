import {
  sourceTree,
  type HowMuchShown,
  type Source,
  type SourceKind,
} from '@aperio/shared';

import type { AccountRow, Calendar, ContactListRow, TaskList } from '../api/types';

/**
 * What the sidebar draws: the tree of the sources as the core lays it out
 * (`cal_core::sources`), with a key, a name and a colour for each row. A key
 * is stored too: which branches are open (`useSidebarExpansion`).
 */

export const LOCAL_ACCOUNT_ID = 'local';

export interface LeafNode {
  key: string;
  kind: SourceKind;
  /** The calendar, the task list or the address book. */
  containerId: string;
  name: string;
  /** Aperio keeps it itself: it has no other name at a provider. */
  isOwn: boolean;
  colorHex: string | null;
  selected: boolean;
  /** The task lists below this one. */
  children: LeafNode[];
}

export interface SectionNode {
  key: string;
  kind: SourceKind;
  shown: HowMuchShown;
  children: LeafNode[];
}

export interface AccountNode {
  key: string;
  accountId: string;
  displayName: string;
  /** What its adapter calls itself. */
  kindName: string;
  shown: HowMuchShown;
  /** None yet for an account whose lists are still being read. */
  children: SectionNode[];
}

/** Every leaf, with what stands below it. */
export function flattenLeaves(leaves: LeafNode[]): LeafNode[] {
  return leaves.flatMap((leaf) => [leaf, ...flattenLeaves(leaf.children)]);
}

export function buildSidebarTree(input: {
  accounts: AccountRow[];
  calendars: Calendar[];
  taskLists: TaskList[];
  contactLists: ContactListRow[];
  selectedCalendarIds: ReadonlySet<string>;
  selectedTaskListIds: ReadonlySet<string>;
  selectedContactListIds: ReadonlySet<string>;
}): AccountNode[] {
  const { accounts, calendars, taskLists, contactLists } = input;
  const selected: Record<SourceKind, ReadonlySet<string>> = {
    calendars: input.selectedCalendarIds,
    tasks: input.selectedTaskListIds,
    contacts: input.selectedContactListIds,
  };
  const accountsById = new Map(accounts.map((account) => [account.id, account]));
  // By account as well: two accounts of one provider can name their address
  // books alike. And by kind: one collection can be a calendar and a task list.
  const containers = new Map<string, Calendar | TaskList | ContactListRow>();
  const keep = (kind: SourceKind, rows: readonly (Calendar | TaskList | ContactListRow)[]) => {
    for (const row of rows) containers.set(`account:${row.account_id}#${kind}#${row.id}`, row);
  };
  keep('calendars', calendars);
  keep('tasks', taskLists);
  keep('contacts', contactLists);
  const leaf = (account: string, kind: SourceKind, source: Source): LeafNode => {
    const key = `${account}#${kind}#${source.id}`;
    const row = containers.get(key);
    return {
      key,
      kind,
      containerId: source.id,
      name: row?.name ?? '',
      isOwn: row?.account_id === LOCAL_ACCOUNT_ID,
      colorHex: row?.color?.hex ?? null,
      selected: source.shown,
      children: source.sources.map((below) => leaf(account, kind, below)),
    };
  };
  const tree = sourceTree(accounts, { calendars, taskLists, contactLists }, (kind, id) =>
    selected[kind].has(id),
  );
  return tree.map(({ id, shown, sections }): AccountNode => {
    const key = `account:${id}`;
    const account = accountsById.get(id);
    return {
      key,
      accountId: id,
      displayName: account?.display_name ?? '',
      kindName: account?.kind_name || (account?.adapter_kind ?? ''),
      shown,
      children: sections.map(
        (section): SectionNode => ({
          key: `${key}#${section.kind}`,
          kind: section.kind,
          shown: section.shown,
          children: section.sources.map((source) => leaf(key, section.kind, source)),
        }),
      ),
    };
  });
}
