// Fixtures of the pending changes, for the tests of their words and of the page
// that shows them.

import type { PendingChange, PendingEdit, Task } from '@aperio/shared';

export function aTask(over: Partial<Task> = {}): Task {
  return {
    id: 'task-1',
    list_id: 'list-1',
    title: 'Milch kaufen',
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
    ...over,
  };
}

/** An edit from Medium to High, as the list says it. */
export function anEdit(over: Partial<PendingEdit> = {}): PendingEdit {
  return {
    before: aTask(),
    after: aTask({ priority: 'high' }),
    fields: ['priority'],
    theirs: null,
    their_fields: [],
    can_keep_mine: false,
    ...over,
  };
}

/** A waiting change of `google`; with `kind: 'delete_task'` a deletion. */
export function aChange(over: Partial<PendingChange> = {}): PendingChange {
  const edit = over.kind === 'delete_task' ? anEdit({ after: null, fields: [] }) : anEdit();
  return {
    id: 'change-1',
    account_id: 'google',
    account_name: null,
    list_id: 'list-1',
    task_id: 'task-1',
    kind: 'edit_task',
    state: 'waiting',
    title: 'Milch kaufen',
    what: edit,
    reason: null,
    unsure: false,
    taken_back: false,
    account_changed: false,
    behind_another: false,
    hold: null,
    next_at_ms: null,
    created_at_ms: 0,
    changed_at_ms: 0,
    ...over,
  };
}
