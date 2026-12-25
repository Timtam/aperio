// Test support for the taskAssignment contract: the two answers of
// shared/taskAssignment.ts, which ask the core, reduced to plain data in and
// plain data out for the contract test; nothing in the app imports this.
import type { TaskUser } from '../api/types';
import {
  clampAssignees,
  taskAssignmentMode,
  type TaskAssignment,
} from '@aperio/shared';

/** A user is its id here; the rule only counts. */
function user(id: string): TaskUser {
  return { id, name: `Name of ${id}`, email: null };
}

export interface ModeInput {
  /** The list's capabilities as the wire carries them, or null for a list
   *  without any; `absent` when the list itself is unknown. */
  capabilities: Record<string, unknown> | null | 'absent';
}

export function answerMode(input: ModeInput): TaskAssignment {
  if (input.capabilities === 'absent') return taskAssignmentMode(undefined);
  return taskAssignmentMode({
    task_capabilities:
      input.capabilities === null ? undefined : (input.capabilities as never),
  });
}

export interface ClampInput {
  mode: TaskAssignment;
  assignees: string[];
}

export function answerClamp(input: ClampInput): string[] {
  return clampAssignees(input.mode, input.assignees.map(user)).map((u) => u.id);
}
