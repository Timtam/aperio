// The assignment rules — this surface's door into `cal_core::task_assignment`.
//
// How many people a list can hold on one task, and what a list of assignees is
// trimmed to: that decision lives in the core, and both surfaces ask it when a
// task is edited. What stays here is the shell — building the question from what
// a caller holds (a user is its id) and laying the answer (positions) back over
// the caller's own user rows. Who holds a task after a status change is asked
// inside the core, by the request that changes it (`host_core::task_status`,
// `host_core::task_edit`). The ownership rule ("is this mine?") is the core's
// (`cal_core::is_mine_or_unassigned`); its last TypeScript copy went when the
// day start moved into the core, which asks it there.
//
// Pinned by `crates/cal-core/tests/fixtures/taskAssignment.json`, measured
// from the TypeScript this replaced; `taskAssignment.contract.test.ts` replays
// it through this door, and the core's own contract test reads the same file.

import type {
  AssignmentModeInput,
  ClampAssigneesInput,
  TaskAssignment,
  TaskCapabilities,
  TaskUser,
} from './types';

// ─────────────────────────────── The door ───────────────────────────────────

/** This surface's door into `cal_core::task_assignment`. */
export interface TaskAssignmentRules {
  taskAssignmentModeJson(inputJson: string): string;
  clampAssigneesJson(inputJson: string): string;
}

let installedRules: TaskAssignmentRules | null = null;

/** Bind this surface's door into the core. */
export function installTaskAssignmentRules(rules: TaskAssignmentRules): void {
  installedRules = rules;
}

function rules(): TaskAssignmentRules {
  if (installedRules === null) {
    // Loud, not a local fallback. A fallback here would be the copy all over
    // again, and its failure is one nobody reports: a task taken on one
    // device and not on the other.
    throw new Error(
      'task assignment rules used before installTaskAssignmentRules() — the ' +
        'surface must bind its door into cal_core::task_assignment at startup',
    );
  }
  return installedRules;
}

/**
 * How many people a task on `list` may be assigned to.
 *
 * ONE implementation for every surface, because the editors would otherwise
 * each decide it — and this is the rule that stops the editor offering a
 * choice the source cannot keep. Absent capabilities mean `none`, the core's
 * `TaskAssignment::default()`: an adapter that has not said it can assign is
 * taken at its word rather than credited with an ability whose failure is
 * silent.
 */
export function taskAssignmentMode(
  list: { task_capabilities?: TaskCapabilities } | undefined,
): TaskAssignment {
  const input: AssignmentModeInput = { capabilities: list?.task_capabilities ?? null };
  return JSON.parse(rules().taskAssignmentModeJson(JSON.stringify(input))) as TaskAssignment;
}

/**
 * Trim `assignees` to what `mode` can actually hold, keeping the FIRST — the
 * same one Todoist's adapter keeps when it clamps (`first_assignee_id`), so
 * the editor and the wire agree about who survives.
 *
 * The guard for a list that keeps one: a form holding two while the picker
 * can show only one would send both, and the adapter would quietly drop one.
 * A move brings nobody along (the core's `move_family`: the people of the list a
 * task leaves are not the next list's), so this is a guard, not the path a move
 * takes.
 *
 * `none` is deliberately NOT emptied. The editor simply does not show the
 * picker there; the task may still carry assignees written by another client,
 * and clearing them on open would destroy what the user was never shown —
 * which is the whole failure this capability exists to stop.
 */
export function clampAssignees(
  mode: TaskAssignment,
  assignees: TaskUser[],
): TaskUser[] {
  const input: ClampAssigneesInput = { mode, assignees: assignees.map((a) => a.id) };
  const positions = JSON.parse(rules().clampAssigneesJson(JSON.stringify(input))) as number[];
  return positions.map((i) => assignees[i]);
}
