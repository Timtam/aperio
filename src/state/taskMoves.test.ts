import { describe, expect, it } from 'vitest';

import { canAssignSection, DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { TaskCapabilities, TaskList } from '../api/types';
import { canMoveTaskBetweenLists, canRecur } from './taskMoves';

const list = (
  id: string,
  accountId: string,
  parentId: string | null = null,
  caps?: Partial<TaskCapabilities>,
): TaskList => ({
  id,
  name: id,
  color: null,
  color_label: null,
  default_sound: null,
  embedded_in_calendar: null,
  read_only: false,
  account_id: accountId,
  parent_id: parentId,
  // No `caps` ⇒ a list with NO capabilities block at all. The wire type says
  // every listed task list carries one (both backends stamp it), so this is a
  // deliberate lie to the compiler: it is the pre-capabilities snapshot shape
  // `capabilitiesOf` exists to survive, and the assertions below are what
  // "falls back to the cal-core default" means.
  task_capabilities: caps
    ? { ...DEFAULT_TASK_CAPABILITIES, ...caps }
    : (undefined as unknown as TaskCapabilities),
});

describe('capability predicates', () => {
  it('move-between-lists defaults to true and respects the flag', () => {
    expect(canMoveTaskBetweenLists(list('a', 'acc'))).toBe(true);
    expect(
      canMoveTaskBetweenLists(list('a', 'acc', null, { move_between_projects: false })),
    ).toBe(false);
  });

  it('section assignment is gated on the sections capability', () => {
    expect(canAssignSection(list('a', 'acc'))).toBe(false); // default
    expect(canAssignSection(list('a', 'acc', null, { sections: true }))).toBe(true);
  });

  it('recurrence support defaults to true and respects the flag', () => {
    // Default (local / CalDAV / Exchange / Vikunja store recurrence)
    expect(canRecur(list('a', 'acc'))).toBe(true);
    // Backends that drop it (Google Tasks / Todoist)
    expect(canRecur(list('a', 'acc', null, { task_recurrence: false }))).toBe(
      false,
    );
  });
});
