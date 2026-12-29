// The turns of a repeating task that are still to come, as a surface knows them.
//
// Which days they fall on the core says (`cal_core::task_occurrences`), with the days of
// a calendar (`calendarWindow.ts`). Here is what a surface makes of one: a copy of the
// task with an id of its own (`<id> occ <day>`), and the way back from that id to the
// task. And two questions about one repeating task: when it comes next, and what "move it
// to this day" can be where the date belongs to the source.

import { coreRule } from './core';
import { toBackend, type TaskRecurrenceValue } from './taskRecurrence';
import type {
  MoveTargetInput,
  NextOccurrenceInput,
  Task,
} from './types';

const OCC_SEP = ' occ ';
// A projection id is EXACTLY the base id followed by ` occ ` + an ISO date, at
// the very end. Matching the whole suffix shape (not just the ` occ ` substring)
// means a real task id that merely CONTAINS ` occ ` somewhere isn't misclassified
// as a projection — only one that literally ends in ` occ YYYY-MM-DD` could
// collide, which no real UUID / provider UID does.
const OCC_SUFFIX_RE = / occ \d{4}-\d{2}-\d{2}$/;

/** Occurrence id for a projected instance of `baseId` on `dateKey`. */
function makeOccurrenceId(baseId: string, dateKey: string): string {
  return `${baseId}${OCC_SEP}${dateKey}`;
}

/** True when `id` (or a task's id) is a projected recurring-task occurrence. */
export function isRecurringProjection(idOrTask: string | { id: string }): boolean {
  const id = typeof idOrTask === 'string' ? idOrTask : idOrTask.id;
  return OCC_SUFFIX_RE.test(id);
}

/** The underlying series/task id for a (possibly projected) task id — strips the
 *  occurrence suffix so an action on a projection routes to the real task. A
 *  no-op for a real task id. */
export function recurringSeriesTaskId(idOrTask: string | { id: string }): string {
  const id = typeof idOrTask === 'string' ? idOrTask : idOrTask.id;
  return id.replace(OCC_SUFFIX_RE, '');
}

/**
 * A turn of `task` that comes on `dateKey`: a copy with that day and an id of its own, so
 * that a chip can show it and a tap on it finds the task. Only to be looked at.
 */
export function turnToCome(task: Task, dateKey: string): Task {
  return {
    ...task,
    id: makeOccurrenceId(task.id, dateKey),
    scheduled_date: dateKey,
    // What waits to be sent is the current turn's.
    pending: null,
  };
}

/** The next scheduled occurrence key (`YYYY-MM-DD`) strictly after `scheduledKey`
 *  for a repeating task, or `null` when the rule has no next step or that was the
 *  last turn of the series. One step of the walk the projector uses. Used by
 *  "skip only this occurrence" on a device reminder, where the current due date
 *  is rolled forward one step instead of deleting the series. */
export function nextTaskOccurrence(
  scheduledKey: string,
  rule: TaskRecurrenceValue,
): string | null {
  const input: NextOccurrenceInput = { scheduled: scheduledKey, rule: toBackend(rule) };
  return coreRule('next_task_occurrence', input);
}

/**
 * What "move this task to `dateKey`" can actually be, given what its source
 * supports.
 *
 * Most backends store the due date on the task, so the answer is simply the day
 * asked for. iOS Reminders does not: there the date is the SERIES anchor, and
 * an arbitrary day written to a repeating reminder does not survive the round
 * trip. It failed silently — the day-start carry-over reported success, the
 * reminder kept its old date, and the day it had been carried to went on
 * showing a read-only preview with no checkbox, which is the shape the bug
 * arrived in.
 *
 * Where the source cannot do it, the honest equivalent is to advance the series
 * by one step — the same move "skip this occurrence" already makes for the same
 * adapters. `advanced` says which of the two happened, so the caller can tell
 * the user rather than quietly doing something else than was asked.
 *
 * Returns the requested day unchanged when there is no later turn (a series
 * that has ended): failing to move is better than moving somewhere invented.
 */
export function occurrenceMoveTarget(
  task: Task,
  dateKey: string | null,
  canRescheduleOccurrence: boolean,
): { date: string | null; advanced: boolean } {
  const input: MoveTargetInput = {
    scheduled_date: task.scheduled_date || null,
    recurrence: task.recurrence ?? null,
    date: dateKey,
    can_reschedule_occurrence: canRescheduleOccurrence,
  };
  return coreRule('occurrence_move_target', input);
}
