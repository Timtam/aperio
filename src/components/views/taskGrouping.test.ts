import { describe, expect, it } from 'vitest';

import { buildEntries } from '@aperio/shared';
import type { Section, TaskUser } from '../../api/types';
import i18n from '../../i18n';
import { aTask } from '@aperio/shared/testing/items';

// Which group a task lands in is the core's (`cal_core::task_grouping` and its
// `taskGrouping.json`). Here: its answer over the tasks a view holds.

const ME: TaskUser = { id: 'u1', name: 'Me', email: null };
const OTHER: TaskUser = { id: 'u2', name: 'Other', email: null };
const LISTS = new Map([['L1', { name: 'Eingang' }]]);
const DOING: Section = { id: 's1', list_id: 'L1', name: 'In Arbeit', color_label: 'c1', order: 1 };

const done = (hour: string) => ({
  status: 'completed' as const,
  completed_at: `2026-05-20T${hour}:00:00Z`,
});

const TASKS = [
  aTask({ id: 'plan', list_id: 'L1', title: 'Plan', section_id: 's1' }),
  aTask({ id: 'step', list_id: 'L1', title: 'Schritt', parent_id: 'plan' }),
  aTask({ id: 'mine', list_id: 'L1', title: 'Meins', ...done('08'), assignees: [ME] }),
  aTask({ id: 'theirs', list_id: 'L1', title: 'Anderes', ...done('17'), assignees: [OTHER] }),
];

const grouped = (collapsed: string[] = []) =>
  buildEntries(
    TASKS,
    LISTS,
    i18n.getFixedT('de'),
    new Set(collapsed),
    { L1: [DOING] },
    '2026-05-21',
    { L1: ME },
  );

describe('the rows of the task view', () => {
  it('are the tasks below headers that say what they hold', () => {
    const { entries } = grouped();
    expect(entries.map(({ task, depth }) => `${depth} ${task.title}`)).toEqual([
      '0 Backlog (2)',
      '1 Eingang (2)',
      '2 In Arbeit (2)',
      '3 Plan',
      '4 Schritt',
      '0 Erledigt – 1 von mir, 1 von anderen',
      '1 Anderes',
      '1 Meins',
    ]);
    expect(entries.map(({ index }) => index)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
  });

  it('are the tasks the view holds, with the name of their list', () => {
    const plan = grouped().entries[3];
    expect(plan.task).toBe(TASKS[0]);
    expect(plan).toMatchObject({ listName: 'Eingang', hasChildren: true, hidden: false });
  });

  it('hold the section a header is of, for its colour and its actions', () => {
    const [backlog, list, section] = grouped().entries;
    expect(section.group).toEqual({ kind: 'section', listId: 'L1', sectionId: 's1', section: DOING });
    expect(section.task.parent_id).toBe(list.task.id);
    expect(list.group).toEqual({ kind: 'list', listId: 'L1' });
    expect(list.task.parent_id).toBe(backlog.task.id);
  });

  it('stay where a group is folded, hidden', () => {
    const { entries, flatTasks } = grouped(['plan']);
    expect(entries.filter(({ hidden }) => hidden).map(({ task }) => task.id)).toEqual(['step']);
    expect(flatTasks).toEqual(entries.map(({ task }) => task));
  });
});
