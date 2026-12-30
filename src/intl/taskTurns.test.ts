import { describe, expect, it } from 'vitest';

import { isRecurringProjection, recurringSeriesTaskId, turnToCome } from '@aperio/shared';

import { aTask } from '@aperio/shared/testing/items';

describe('turnToCome / isRecurringProjection / recurringSeriesTaskId', () => {
  it('makes a turn that leads back to its task and waits for nothing', () => {
    const task = aTask({
      id: 't1',
      scheduled_date: '2026-05-01',
      scheduled_time: '09:00',
      pending: 'not_sent',
    });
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
