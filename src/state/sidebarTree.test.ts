import { describe, expect, it } from 'vitest';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

import type { AccountRow, Calendar, ContactListRow, TaskList } from '../api/types';
import { buildSidebarTree, flattenLeaves } from './sidebarTree';

/** The order, the nesting and how much of it is shown are the core's
 *  (`cal_core::sources`). */

const account = (id: string, display_name: string): AccountRow => ({
  id,
  adapter_kind: 'caldav' as AccountRow['adapter_kind'],
  kind_name: 'CalDAV',
  kind_short_name: 'CalDAV',
  plugin_loaded: true,
  is_videoconference: false,
  holds_data: true,
  takes_new_task_lists: false,
  offers: [],
  repair: null,
  display_name,
  config_json: '{}',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
});

const list = (id: string, name: string, parent_id: string | null = null): TaskList => ({
  id,
  name,
  color: null,
  color_label: null,
  default_sound: null,
  embedded_in_calendar: null,
  read_only: false,
  account_id: 'work',
  parent_id,
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
});

const tree = () =>
  buildSidebarTree({
    accounts: [account('work', 'Work'), account('home', 'Home')],
    calendars: [
      { id: 'c', name: 'Team', account_id: 'work', color: { hex: '#1e88e5' } } as Calendar,
    ],
    taskLists: [list('p', 'Projects'), list('k', 'Kitchen', 'p')],
    // Both accounts call theirs alike.
    contactLists: ['work', 'home'].map(
      (account_id) => ({ id: 'book', name: `Book ${account_id}`, account_id }) as ContactListRow,
    ),
    selectedCalendarIds: new Set(['c']),
    selectedTaskListIds: new Set(['k']),
    selectedContactListIds: new Set(),
  });

describe('buildSidebarTree', () => {
  it('names an account and its adapter, and says how much of it is shown', () => {
    expect(
      tree().map(({ key, accountId, displayName, kindName, shown }) => [
        ...[key, accountId, displayName, kindName, shown],
      ]),
    ).toEqual([
      ['account:home', 'home', 'Home', 'CalDAV', 'none'],
      ['account:work', 'work', 'Work', 'CalDAV', 'some'],
    ]);
  });

  it('tells the calendar of a collection from its task list, which has the same id', () => {
    const [account_] = buildSidebarTree({
      accounts: [account('work', 'Work')],
      calendars: [
        { id: 'both', name: 'Days', account_id: 'work', color: { hex: '#1e88e5' } } as Calendar,
      ],
      taskLists: [list('both', 'Chores')],
      contactLists: [],
      selectedCalendarIds: new Set(),
      selectedTaskListIds: new Set(['both']),
      selectedContactListIds: new Set(),
    });
    const leaves = account_.children.flatMap((part) => part.children);
    expect(leaves.map(({ name, colorHex, selected }) => [name, colorHex, selected])).toEqual([
      ['Days', '#1e88e5', false],
      ['Chores', null, true],
    ]);
  });

  it('gives each leaf its name, its colour and whether it is shown', () => {
    const [calendars] = tree()[1].children;
    expect([calendars.key, calendars.kind]).toEqual(['account:work#calendars', 'calendars']);
    expect(calendars.children).toEqual([
      {
        key: 'account:work#calendars#c',
        kind: 'calendars',
        containerId: 'c',
        name: 'Team',
        isOwn: false,
        colorHex: '#1e88e5',
        selected: true,
        children: [],
      },
    ]);
  });

  it('keeps address books of one id apart by their account', () => {
    const books = tree().map(({ children }) => children.find(({ kind }) => kind === 'contacts'));
    expect(books.map((section) => section?.children[0].name)).toEqual(['Book home', 'Book work']);
  });

  it('puts a task list below its parent, and walks both', () => {
    const lists = tree()[1].children.find(({ kind }) => kind === 'tasks');
    expect(lists?.children.map((leaf) => leaf.name)).toEqual(['Projects']);
    const all = flattenLeaves(lists?.children ?? []);
    expect(all.map((leaf) => [leaf.name, leaf.selected])).toEqual([
      ['Projects', false],
      ['Kitchen', true],
    ]);
  });
});
