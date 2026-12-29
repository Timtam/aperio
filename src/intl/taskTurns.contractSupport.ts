// Test support for the contract test: the two answers of shared/taskTurns.ts, which ask the
// core, reduced to plain data in and plain data out. Nothing in the app imports this.
import type { Task, TaskRecurrence } from '../api/types';
import {
  fromBackend,
  nextTaskOccurrence,
  occurrenceMoveTarget,
} from '@aperio/shared';

export interface NextInput {
  scheduled: string;
  /** The wire shape, or null (no rule). */
  rule: TaskRecurrence | null;
}

export function answerNext(input: NextInput): string | null {
  return nextTaskOccurrence(input.scheduled, fromBackend(input.rule));
}

export interface MoveInput {
  task: Partial<Task>;
  dateKey: string | null;
  canRescheduleOccurrence: boolean;
}

export function answerMove(
  input: MoveInput,
  baseTask: Task,
): { date: string | null; advanced: boolean } {
  return occurrenceMoveTarget(
    { ...baseTask, ...input.task } as Task,
    input.dateKey,
    input.canRescheduleOccurrence,
  );
}
