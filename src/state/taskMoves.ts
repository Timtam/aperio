// What a list's adapter can do with its tasks (TASKS-11).
//
// Pure predicates the UI consults before offering a move or a field, so the
// task dialog and the task view gate identically.
//
// All predicates read the backend-stamped `TaskList.task_capabilities`.
// An absent capabilities block falls back to the cal-core-native
// default (flat lists, single-level subtasks, cross-list move) so a
// list from a pre-capabilities snapshot still behaves sensibly.

import { canSetTaskTime, capabilitiesOf } from '@aperio/shared';

import type { TaskList } from '../api/types';

/**
 * Can a task be moved out of `sourceList` into a different list?
 * Gated on the *source* adapter's `move_between_projects` — Todoist's
 * REST v2 can't change a task's project, so it declares `false` and we
 * lock the list picker for its tasks.
 */
export function canMoveTaskBetweenLists(
  sourceList: TaskList | undefined,
): boolean {
  return capabilitiesOf(sourceList).move_between_projects;
}

/** Can tasks in `list` carry a recurrence the adapter actually stores?
 *  Backends that can't round-trip it (Google Tasks has no recurrence;
 *  Todoist uses natural-language due strings; CalDAV + EWS task
 *  recurrence isn't implemented yet) report false, and the task editor
 *  hides the recurrence control rather than dropping the rule on save.
 *  The finer `recurrence` capability then says which shapes a supporting
 *  backend can store (e.g. Vikunja's limited set). */
export function canRecur(list: TaskList | undefined): boolean {
  return capabilitiesOf(list).task_recurrence;
}

/**
 * Can a task in `list` carry the END of its planned block?
 *
 * Rarer than a time of day: only the local store, CalDAV, Vikunja and Todoist
 * have somewhere to put one, so this is opted into rather than assumed.
 */
export function canSetTaskSpan(list: TaskList | undefined): boolean {
  return (capabilitiesOf(list).task_span ?? false) && canSetTaskTime(list);
}
