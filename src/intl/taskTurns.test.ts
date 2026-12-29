import { describe, expect, it } from 'vitest';

import {
  TASK_RECURRENCE_DEFAULT,
  isRecurringProjection,
  nextTaskOccurrence,
  occurrenceMoveTarget,
  recurringSeriesTaskId,
  toBackend,
  turnToCome,
  type TaskRecurrenceValue,
} from '@aperio/shared';

import type { Task, TaskRecurrence } from '../api/types';

const baseTask: Task = {
  id: 't1',
  list_id: 'list',
  title: 'thing',
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  scheduled_date: null,
  scheduled_time: null,
  scheduled_end_time: null,
  deadline_date: null,
  deadline_time: null,
  deadline_reminder_days: null,
  recurrence: null,
  resurface_date: null,
  series_id: null,
  parent_id: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  sound: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  completed_at: null,
  etag: null,
};

/** Backend recurrence JSON (what `Task.recurrence` holds) from a value patch. */
function rule(patch: Partial<TaskRecurrenceValue>): TaskRecurrence | null {
  return toBackend({ ...TASK_RECURRENCE_DEFAULT, ...patch });
}

describe('turnToCome / isRecurringProjection / recurringSeriesTaskId', () => {
  it('makes a turn that leads back to its task and waits for nothing', () => {
    const task: Task = {
      ...baseTask,
      scheduled_date: '2026-05-01',
      scheduled_time: '09:00',
      pending: 'not_sent',
    };
    const turn = turnToCome(task, '2026-05-02');
    expect(turn).toEqual({
      ...task,
      id: 't1 occ 2026-05-02',
      scheduled_date: '2026-05-02',
      pending: null, // its change is the current turn's
    });
    expect(isRecurringProjection(turn)).toBe(true);
    expect(isRecurringProjection(task)).toBe(false);
    expect(recurringSeriesTaskId(turn)).toBe('t1');
    expect(recurringSeriesTaskId(task)).toBe('t1');
  });

  it('accepts a task object as well as a bare id', () => {
    expect(isRecurringProjection({ id: 't1 occ 2026-05-02' })).toBe(true);
    expect(isRecurringProjection({ id: 't1' })).toBe(false);
    expect(recurringSeriesTaskId({ id: 't9 occ 2026-01-01' })).toBe('t9');
  });

  it('does not misclassify a real id that merely contains " occ "', () => {
    // Only an id ending in ` occ YYYY-MM-DD` is a projection — a real id that
    // happens to contain " occ " elsewhere (or without a date suffix) is left
    // interactive and unmodified.
    expect(isRecurringProjection('my occ notes')).toBe(false);
    expect(isRecurringProjection('occ 2026-05-02 leading')).toBe(false);
    expect(recurringSeriesTaskId('my occ notes')).toBe('my occ notes');
    // A base id that itself contains " occ " still round-trips: only the final
    // occurrence suffix is stripped.
    expect(recurringSeriesTaskId('my occ notes occ 2026-05-02')).toBe('my occ notes');
  });
});

describe('nextTaskOccurrence', () => {
  const val = (patch: Partial<TaskRecurrenceValue>): TaskRecurrenceValue => ({
    ...TASK_RECURRENCE_DEFAULT,
    ...patch,
  });

  it('advances a daily rule by its interval', () => {
    expect(nextTaskOccurrence('2026-06-25', val({ freq: 'DAILY', interval: 2 }))).toBe(
      '2026-06-27',
    );
  });

  it('advances a plain weekly rule by seven days', () => {
    expect(nextTaskOccurrence('2026-06-25', val({ freq: 'WEEKLY' }))).toBe('2026-07-02');
  });

  it('returns null once the next step is past an UNTIL end', () => {
    expect(
      nextTaskOccurrence(
        '2026-06-25',
        val({ freq: 'DAILY', endMode: 'UNTIL', until: '2026-06-25' }),
      ),
    ).toBeNull();
  });
});

describe('occurrenceMoveTarget', () => {
  const repeating = {
    id: 'gehoertraining',
    list_id: 'device',
    scheduled_date: '2026-08-01',
    recurrence: rule({ freq: 'DAILY' }),
  } as unknown as Task;

  it('passes the requested day through where the source can store it', () => {
    expect(occurrenceMoveTarget(repeating, '2026-08-05', true)).toEqual({
      date: '2026-08-05',
      advanced: false,
    });
  });

  it('advances the series where the source owns the date', () => {
    // iOS Reminders: the due date is the series anchor, so an arbitrary day
    // does not survive the round trip. One step forward is what it CAN do —
    // and the caller is told, because that is not the day that was tapped.
    expect(occurrenceMoveTarget(repeating, '2026-08-05', false)).toEqual({
      date: '2026-08-02',
      advanced: true,
    });
  });

  it('leaves a non-repeating task alone even on such a source', () => {
    const once = { ...repeating, recurrence: null } as unknown as Task;
    expect(occurrenceMoveTarget(once, '2026-08-05', false)).toEqual({
      date: '2026-08-05',
      advanced: false,
    });
  });

  it('does not invent a day when clearing the date', () => {
    expect(occurrenceMoveTarget(repeating, null, false)).toEqual({
      date: null,
      advanced: false,
    });
  });
});
