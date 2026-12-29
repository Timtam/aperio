import { describe, expect, it } from 'vitest';

import type { Task } from '../api/types';
import { type DayTaskEntry, mergeDayItems } from './taskDay';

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

describe('mergeDayItems', () => {
  const eventTime = (e: { start: string }) => new Date(e.start).getTime();
  // The split is by the entry's time, the core's answer.
  const entry = (task: Task, time: string | null): DayTaskEntry => ({
    task,
    time,
    endTime: null,
    isDue: false,
    below: null,
    above: null,
  });

  it('interleaves timed tasks with events sorted by time', () => {
    const events = [
      { id: 'morning', start: '2026-05-22T09:00:00' },
      { id: 'afternoon', start: '2026-05-22T15:00:00' },
    ];
    const entries = [
      entry(
        { ...baseTask, id: 'task-noon', scheduled_date: '2026-05-22', scheduled_time: '14:00:00' },
        '14:00:00',
      ),
    ];
    const { timed, untimed } = mergeDayItems(events, entries, '2026-05-22', eventTime);
    expect(timed.map((i) => (i.kind === 'event' ? i.event.id : i.task.id))).toEqual([
      'morning',
      'task-noon',
      'afternoon',
    ]);
    // A task item keeps its entry, so a chip reads its facts from the row.
    const item = timed[1];
    expect(item.kind === 'task' ? item.entry.time : null).toBe('14:00:00');
    expect(untimed).toEqual([]);
  });

  it('untimed entries go into the second bucket, not into the timed lane', () => {
    const events = [{ id: 'meeting', start: '2026-05-22T09:00:00' }];
    const entries = [
      entry({ ...baseTask, id: 'sched', scheduled_date: '2026-05-21' }, null),
      entry({ ...baseTask, id: 'no-time', scheduled_date: '2026-05-21' }, null),
    ];
    const { timed, untimed } = mergeDayItems(events, entries, '2026-05-21', eventTime);
    expect(timed.map((i) => (i.kind === 'event' ? i.event.id : i.task.id))).toEqual(['meeting']);
    expect(untimed.map((e) => e.task.id)).toEqual(['sched', 'no-time']);
  });
});
